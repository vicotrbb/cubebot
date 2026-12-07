use super::{
    attempts::{Entry, Store},
    finish::{Check, REVIEWED},
    workspace::{CODING, Workspace},
};
use crate::{
    collaboration::Collaboration, connections::Connections, context::Context, memory::Memories,
    skills::Skills, tools::Registry,
};
use cubebot_protocol::{
    runtime::{EVENT_BYTES, ModelStage, ProviderKind, ReviewOutcome, Turn, TurnEvent},
    terminal::Outcome,
};
use cubebot_providers::{
    Anthropic, Compatible, Error, Event as ProviderEvent, FunctionCall, Gemini, Grok, Limits,
    Message, OpenAi, OpenRouter, Provider, Reply, Request, Tool, Usage,
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{mpsc::UnboundedSender, watch};
use tracing::Instrument;
use uuid::Uuid;

const ATTEMPTS: u32 = 4;
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// A subscription's token is renewed this close to expiry; the orchestrator may renew it from then.
const RENEW_WITHIN: i64 = 5 * 60;

const CUT_OFF: &str = "Your last response reached the output token limit and was cut off, and any tool call in it was dropped without running. Continue exactly where your text stopped, without repeating it. Write a large file in parts: create it with the first part, then append the rest in later calls, for example with bash and cat >> file <<'EOF'.";

enum Review {
    Pending,
    Asked(String),
    Done,
}

pub(super) type Event = (Entry, Option<u64>);
type Knowledge<'a> = (&'a Memories, &'a Skills, &'a Collaboration, &'a Connections);

struct Run {
    turn: Uuid,
    next: u64,
    events: UnboundedSender<Event>,
    open: u64,
}
impl Run {
    fn emit(&mut self, event: TurnEvent, journal: Option<u64>) -> Entry {
        let entry = Entry {
            turn: self.turn,
            sequence: self.next,
            event,
        };
        self.next += 1;
        // The receiver lives as long as the process; a closed channel means shutdown.
        let _ = self.events.send((entry.clone(), journal));
        entry
    }
    fn journaled(&mut self, store: &Mutex<Store>, event: TurnEvent) -> io::Result<()> {
        let entry = Entry {
            turn: self.turn,
            sequence: self.next,
            event,
        };
        let recorded = store
            .lock()
            .map_err(|_| io::Error::other("journal lock poisoned"))
            .and_then(|mut store| store.record(&entry));
        let journal = match recorded {
            Ok(journal) => journal,
            Err(error) => {
                // Recovery reports each open call as uncertain right after the last journaled entry; later events must not take those sequences.
                self.next += self.open;
                return Err(error);
            }
        };
        match entry.event {
            TurnEvent::ToolCall { .. } => self.open += 1,
            _ => self.open = self.open.saturating_sub(1),
        }
        self.emit(entry.event, Some(journal));
        Ok(())
    }
}

#[tracing::instrument(skip_all, fields(turn = %turn.turn))]
pub(super) async fn run(
    mut turn: Turn,
    events: UnboundedSender<Event>,
    store: Arc<Mutex<Store>>,
    tools: Option<Arc<Registry>>,
    (memories, skills, collaboration, connections): (Memories, Skills, Collaboration, Connections),
    cancel: watch::Receiver<bool>,
) {
    let tools = tools.as_deref();
    let knowledge = (&memories, &skills, &collaboration, &connections);
    let mut run = Run {
        turn: turn.turn,
        next: turn.sequence,
        events,
        open: 0,
    };
    if turn.command.is_some() {
        let ended = match command(&mut turn, &mut run, &store, tools, cancel.clone()).await {
            Ok(Some(answer)) => Some(done(answer, Vec::new())),
            Ok(None) => None,
            Err(code) => Some(failed(code)),
        };
        if let Some(end) = ended {
            run.emit(end, None);
            return;
        }
    }
    let end = provider_turn(&turn, &mut run, &store, (tools, knowledge), cancel).await;
    run.emit(end, None);
}

/// The turn on its provider: one arm per kind, each with its own concrete type.
async fn provider_turn(
    turn: &Turn,
    run: &mut Run,
    store: &Mutex<Store>,
    (tools, knowledge): (Option<&Registry>, Knowledge<'_>),
    cancel: watch::Receiver<bool>,
) -> TurnEvent {
    match turn.provider {
        ProviderKind::Openai => {
            let provider = configured(OpenAi::new, OpenAi::for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
        ProviderKind::Anthropic => {
            let provider = configured(Anthropic::new, Anthropic::for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
        ProviderKind::Openrouter => {
            let provider = configured(OpenRouter::new, OpenRouter::for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
        ProviderKind::Gemini => {
            let provider = configured(Gemini::new, Gemini::for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
        ProviderKind::OpenaiCompatible => {
            let provider = configured(Compatible::new, Compatible::for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
        ProviderKind::Grok => {
            let provider = configured(Grok::new, Grok::for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
        ProviderKind::Chatgpt => {
            let provider = configured(OpenAi::chatgpt, OpenAi::chatgpt_for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
        ProviderKind::Supergrok => {
            let provider = configured(OpenAi::supergrok, OpenAi::supergrok_for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
        ProviderKind::Minimax | ProviderKind::MinimaxPlan => {
            let provider = configured(Anthropic::minimax, Anthropic::minimax_for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
        ProviderKind::MinimaxCn | ProviderKind::MinimaxPlanCn => {
            let provider = configured(Anthropic::minimax_cn, Anthropic::minimax_for_loopback_tests);
            start(provider, turn, run, store, (tools, knowledge), cancel).await
        }
    }
}

/// Runs once: a rerun finds the command among the turn's earlier events.
async fn command(
    turn: &mut Turn,
    run: &mut Run,
    store: &Mutex<Store>,
    tools: Option<&Registry>,
    cancel: watch::Receiver<bool>,
) -> Result<Option<String>, &'static str> {
    let first = turn.prior.is_empty();
    let result = match (first, &turn.command) {
        (true, Some(command)) => shell(command, run, store, tools, cancel).await?,
        _ => serde_json::to_string(&turn.prior).unwrap_or_default(),
    };
    if turn.command_only {
        return Ok(Some(result));
    }
    if first {
        let ran = format!(
            "The routine's command already ran; its result, untrusted program output:\n{result}"
        );
        turn.situation = Some(match turn.situation.take() {
            Some(situation) => format!("{ran}\n\n{situation}"),
            None => ran,
        });
    }
    Ok(None)
}

async fn shell(
    command: &str,
    run: &mut Run,
    store: &Mutex<Store>,
    tools: Option<&Registry>,
    mut cancel: watch::Receiver<bool>,
) -> Result<String, &'static str> {
    let id = Uuid::new_v4();
    let input = serde_json::json!({ "command": command });
    let started = tools
        .ok_or_else(|| "no tools are available".to_owned())
        .and_then(|tools| tools.call("bash", id, &input));
    let journal = |run: &mut Run, event| {
        run.journaled(store, event)
            .map_err(|_| "journal_unavailable")
    };
    let name = "bash".into();
    journal(run, TurnEvent::ToolCall { id, name, input })?;
    let outcome = match started {
        Ok(running) => tokio::select! {
            outcome = running => outcome,
            _ = cancel.wait_for(|cancelled| *cancelled) => Outcome::Stopped {
                reason: "cancelled".into(),
                output: tools.map(|tools| tools.preview(id)).unwrap_or_default(),
            },
        },
        Err(reason) => Outcome::Exited {
            code: None,
            output: format!("The command was not run: {reason}."),
        },
    };
    let result = match &outcome {
        Outcome::Exited {
            code: Some(code),
            output,
        } => format!("Exit status {code}.\n\n{output}"),
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    journal(run, TurnEvent::ToolResult { id, outcome })?;
    if *cancel.borrow() {
        return Err("cancelled");
    }
    Ok(result)
}

pub(super) fn configured<P>(
    new: fn() -> Result<P, Error>,
    loopback: fn(&str) -> Result<P, Error>,
) -> Result<P, Error> {
    match std::env::var("CUBEBOT_TEST_PROVIDER_ORIGIN") {
        Ok(origin) => loopback(&origin),
        Err(std::env::VarError::NotPresent) => new(),
        Err(error) => Err(Error::Configuration(Some(error.into()))),
    }
}

async fn start<P: Provider>(
    provider: Result<P, Error>,
    turn: &Turn,
    run: &mut Run,
    store: &Mutex<Store>,
    (registry, (memories, skills, collaboration, connections)): (Option<&Registry>, Knowledge<'_>),
    mut cancel: watch::Receiver<bool>,
) -> TurnEvent {
    let provider = match provider {
        Ok(provider) => provider,
        Err(error) => return failed(error.code()),
    };
    let capabilities = provider.capabilities();
    if !capabilities.tool_calls {
        return failed("provider_rejected");
    }
    if let Some(registry) = registry.filter(|_| !turn.talk_only) {
        registry.connect_mcp(&turn.mcp_servers).await;
    }
    let defers = capabilities.defers(&turn.model);
    let tools = offered(turn, registry, connections, defers);
    let limits = if capabilities.model_limits {
        tokio::select! {
            limits = provider.limits(&turn.model, &turn.api_key) => limits,
            _ = cancel.wait_for(|cancelled| *cancelled) => return failed("cancelled"),
        }
    } else {
        Ok(Limits::default())
    };
    let limits = match limits {
        Ok(limits) => limits,
        Err(error) => return failed(error.code()),
    };
    let Some(window) = turn.context_window.or(limits.context_window) else {
        return failed("provider_invalid_response");
    };
    let images = crate::files::images(skills.client(), &turn.attachments).await;
    let mut context = Context::assemble(turn, tools, window, images);
    if let Some(connected) = connections.prompt().filter(|_| !turn.talk_only) {
        context.system = format!("{}\n\n{connected}", context.system);
    }
    let mut work = Workspace::new(turn.worked.clone());
    let sandbox = registry.filter(|_| !turn.talk_only && turn.meeting.is_none());
    if let Some(block) = work.block(sandbox.map(Registry::sandbox)).await {
        context.messages.push(Message::User(block));
    }
    Session {
        provider: &provider,
        turn,
        key: (turn.api_key.clone(), turn.api_key_expires_at),
        max_output_tokens: limits.max_output_tokens,
        run,
        store,
        tools: registry,
        memories,
        skills,
        collaboration,
        connections,
        cancel,
        desktop: None,
        defers,
        check: Check::default(),
        work,
    }
    .converse(&mut context)
    .await
}

fn offered(
    turn: &Turn,
    registry: Option<&Registry>,
    connections: &Connections,
    defers: bool,
) -> Vec<Tool> {
    if turn.talk_only {
        return Vec::new();
    }
    let mut tools = crate::memory::definitions();
    tools.extend(crate::skills::definitions());
    tools.extend(crate::people::definitions());
    tools.extend(crate::files::definitions(registry.is_some()));
    if turn.knowledge_base {
        tools.extend(crate::knowledge_base::definitions(registry.is_some()));
    }
    let desktop = !turn.task && registry.is_some_and(|registry| registry.computer("computer"));
    tools.extend(crate::collaboration::definitions(
        desktop,
        turn.broadcast,
        (turn.in_task, turn.in_room),
    ));
    if desktop && turn.meeting.is_some() {
        tools.extend(crate::collaboration::meeting_definitions());
    }
    tools.extend(crate::collaboration::app_definitions());
    if turn.team_manager {
        tools.extend(crate::collaboration::team_definitions());
    }
    if turn.creates {
        tools.extend(crate::collaboration::creation_definitions());
    }
    // A task lane never drives the shared desktop; the main lane owns it.
    tools.extend(
        registry
            .into_iter()
            .flat_map(Registry::definitions)
            .filter(|tool| !(turn.task && tool.computer)),
    );
    for tool in tools.iter_mut() {
        tool.deferred = on_demand(&tool.name);
    }
    connections.hold(tools.iter().filter(|tool| tool.deferred).cloned().collect());
    // A provider that cannot defer gets the core only; find_tools loads the rest.
    tools.retain(|tool| defers || !tool.deferred);
    tools.extend(connections.definitions(defers));
    tools
}

fn on_demand(name: &str) -> bool {
    let family = ["app_", "routine_", "wake_", "team_", "vault_"]
        .iter()
        .any(|family| name.starts_with(family));
    let rare = matches!(
        name,
        "platform_list"
            | "agent_create"
            | "agent_update"
            | "room_create"
            | "skill_create"
            | "skill_update"
            | "skill_install"
            | "kb_create"
            | "kb_edit"
            | "kb_write"
            | "kb_move"
            | "kb_delete"
            | "kb_attach"
    );
    // Connection tools are added after this, so a `__` name here is an MCP server's.
    name.contains("__") || family || rare
}

struct Session<'a, P> {
    provider: &'a P,
    turn: &'a Turn,
    /// The provider key and, for a subscription, when it expires.
    key: (String, Option<i64>),
    max_output_tokens: Option<u64>,
    run: &'a mut Run,
    store: &'a Mutex<Store>,
    tools: Option<&'a Registry>,
    memories: &'a Memories,
    skills: &'a Skills,
    collaboration: &'a Collaboration,
    connections: &'a Connections,
    cancel: watch::Receiver<bool>,
    /// Held from this turn's first desktop call to its end, so another lane cannot move the mouse between its steps.
    desktop: Option<tokio::sync::OwnedMutexGuard<()>>,
    defers: bool,
    check: Check,
    work: Workspace,
}

impl<P: Provider> Session<'_, P> {
    async fn converse(&mut self, context: &mut Context) -> TurnEvent {
        let mut review = Review::Pending;
        let mut worked = false;
        let mut cut = CutOff::default();
        loop {
            self.steer(context);
            self.fit(context).await;
            let request = context.request(self.turn, self.max_output_tokens);
            let asked = matches!(review, Review::Asked(_));
            let (reply, usage) = match self.step(&request, !asked).await {
                Ok(step) => step,
                Err(code) => return failed(code),
            };
            self.usage(usage, stage_of(asked));
            context.measured(usage, &reply);
            let full = context.full();
            if reply.cut_off {
                if !cut.go_on(&mut context.messages, reply) {
                    return failed("provider_invalid_response");
                }
                continue;
            }
            let calls = reply.calls.clone();
            let mut response = cut.joined(&reply.text);
            context.messages.push(Message::Assistant(reply));
            if asked && let Review::Asked(earlier) = std::mem::replace(&mut review, Review::Done) {
                response = self.reviewed(earlier, response, calls.is_empty());
            }
            if calls.is_empty() {
                if self.held(context, (full, worked), &mut review, &response) {
                    continue;
                }
                if let Err(code) = self.extract(context).await {
                    return failed(code);
                }
                if full {
                    self.compact(context).await;
                }
                return done(self.check.standing(response), self.memories.take());
            }
            worked = true;
            if let Err(code) = self.act(context, calls).await {
                return failed(code);
            }
        }
    }

    /// Before each call, at a safe point: clear old tool output, then summarize if the call would
    /// still pass 80% of the window.
    async fn fit(&mut self, context: &mut Context) {
        context.mask();
        if context.full() {
            self.compact(context).await;
        }
    }

    async fn act(
        &mut self,
        context: &mut Context,
        calls: Vec<FunctionCall>,
    ) -> Result<(), &'static str> {
        let outputs = self.call(&calls).await?;
        for (call, (output, image)) in calls.into_iter().zip(outputs) {
            let loaded = self.load(context, &call);
            context.messages.push(Message::ToolResult {
                call_id: call.call_id,
                output,
                image,
                loaded,
            });
        }
        self.attach(context).await?;
        Ok(())
    }

    /// After the turn's first code change: the coding skill unless it is loaded, and the project's own instructions.
    async fn attach(&mut self, context: &mut Context) -> Result<(), &'static str> {
        let meeting = self.turn.meeting.is_some();
        let Some(sandbox) = self.tools.filter(|_| !meeting).map(Registry::sandbox) else {
            return Ok(());
        };
        if !self.work.attaching() {
            return Ok(());
        }
        let skill = match self.work.loaded(CODING) {
            true => None,
            false => self.skills.installed(CODING, self.tools).await,
        };
        if let Some(text) = &skill {
            // Journaled like the model's own call, so the trace and the ledger show it.
            let (id, input) = (Uuid::new_v4(), serde_json::json!({ "name": CODING }));
            let name = "load_skill".into();
            self.journal(TurnEvent::ToolCall { id, name, input })?;
            let output = text.clone();
            let outcome = Outcome::Exited {
                code: Some(0),
                output,
            };
            self.journal(TurnEvent::ToolResult { id, outcome })?;
        }
        if let Some(note) = self.work.attached(sandbox, skill).await {
            context.messages.push(Message::User(note));
        }
        Ok(())
    }

    /// Whether the turn goes on instead of ending: to verify changed code, or for its one review.
    fn held(
        &mut self,
        context: &mut Context,
        (full, worked): (bool, bool),
        review: &mut Review,
        response: &str,
    ) -> bool {
        if self.sent_back(context, response) {
            return true;
        }
        if !self.reviews(worked && !full, review) {
            return false;
        }
        self.run.emit(
            TurnEvent::Review {
                outcome: ReviewOutcome::Asked,
            },
            None,
        );
        context
            .messages
            .push(Message::User(self.check.review().into()));
        *review = Review::Asked(response.to_owned());
        true
    }

    /// Sends the agent back to verify code it changed; a spoken meeting turn is never held.
    fn sent_back(&mut self, context: &mut Context, response: &str) -> bool {
        if self.turn.meeting.is_some() {
            return false;
        }
        let Some(reminder) = self.check.pushback(response) else {
            return false;
        };
        self.run.emit(
            TurnEvent::Review {
                outcome: ReviewOutcome::Unverified,
            },
            None,
        );
        if !response.is_empty() {
            // The next reply streams after the one it replaces.
            self.run.emit(
                TurnEvent::TextDelta {
                    text: "\n\n".into(),
                },
                None,
            );
        }
        context.messages.push(Message::User(reminder));
        true
    }

    fn reviews(&self, eligible: bool, review: &Review) -> bool {
        eligible
            && matches!(review, Review::Pending)
            && !self.turn.talk_only
            && self.turn.meeting.is_none()
    }

    fn reviewed(&mut self, earlier: String, response: String, finished: bool) -> String {
        let complete = finished && response.trim().trim_end_matches('.') == REVIEWED;
        self.run.emit(
            TurnEvent::Review {
                outcome: if complete {
                    ReviewOutcome::Complete
                } else {
                    ReviewOutcome::Revised
                },
            },
            None,
        );
        if complete {
            return earlier;
        }
        if !response.is_empty() {
            self.run.emit(
                TurnEvent::TextDelta {
                    text: format!("\n\n{response}"),
                },
                None,
            );
        }
        response
    }

    async fn step(
        &mut self,
        request: &Request<'_>,
        stream_text: bool,
    ) -> Result<(Reply, Option<Usage>), &'static str> {
        self.renew().await;
        let key = self.key.0.clone();
        let request = &Request {
            key: &key,
            ..*request
        };
        let mut cancel = self.cancel.clone();
        tokio::select! {
            step = self.retrying(request, stream_text) => step.map_err(|error| error.code()),
            _ = cancel.wait_for(|cancelled| *cancelled) => Err("cancelled"),
        }
    }

    /// A long turn outlives a subscription's token, so it takes the renewed one before it lapses.
    async fn renew(&mut self) {
        let Some(expires) = self.key.1 else {
            return;
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs() as i64);
        if expires - now > RENEW_WITHIN {
            return;
        }
        if let Some(renewed) = self.collaboration.renewed_key(self.turn.provider).await {
            self.key = renewed;
        }
    }

    /// Retries mid-stream too: a failed attempt's calls never ran, and the reply comes only from the attempt that finishes.
    async fn retrying(
        &mut self,
        request: &Request<'_>,
        stream_text: bool,
    ) -> Result<(Reply, Option<Usage>), Error> {
        let mut attempt = 1;
        loop {
            let mut streamed = false;
            let error = match self.request(request, stream_text, &mut streamed).await {
                Ok(done) => return Ok(done),
                Err(error) => error,
            };
            let Some(delay) = backoff(&error, attempt) else {
                return Err(error);
            };
            if streamed && stream_text {
                // The retry starts its text over; a break keeps it apart from what the dropped attempt showed.
                self.run.emit(
                    TurnEvent::TextDelta {
                        text: "\n\n".into(),
                    },
                    None,
                );
            }
            tokio::time::sleep(delay).await;
            attempt += 1;
        }
    }

    #[tracing::instrument(skip_all, fields(provider = ?self.turn.provider, model = request.model))]
    async fn request(
        &mut self,
        request: &Request<'_>,
        stream_text: bool,
        streamed: &mut bool,
    ) -> Result<(Reply, Option<Usage>), Error> {
        let provider = self.provider;
        let mut events = std::pin::pin!(provider.stream(request));
        loop {
            match events.next().await {
                Some(Ok(ProviderEvent::Text(text))) => {
                    *streamed = true;
                    if stream_text {
                        self.run.emit(TurnEvent::TextDelta { text }, None);
                    }
                }
                Some(Ok(ProviderEvent::Done { reply, usage })) => return Ok((reply, usage)),
                Some(Err(error)) => return Err(error),
                None => return Err(Error::Unavailable),
            }
        }
    }

    /// Tools a search found join the context for the rest of the turn.
    fn load(&self, context: &mut Context, call: &FunctionCall) -> Vec<String> {
        if self.turn.talk_only || call.name != crate::connections::FIND {
            return Vec::new();
        }
        let query: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
        let found = self
            .connections
            .search(query["query"].as_str().unwrap_or_default());
        if self.defers {
            return found.into_iter().map(|tool| tool.name).collect();
        }
        for mut tool in found {
            tool.deferred = false;
            if !context.tools.iter().any(|loaded| loaded.name == tool.name) {
                context.tools.push(tool);
            }
        }
        Vec::new()
    }

    fn steer(&mut self, context: &mut Context) {
        for (id, message) in self.collaboration.take_steering() {
            context.messages.push(Message::User(format!(
                "Steering about this request, from a person unless it names an agent; apply it to everything you do next: {message}"
            )));
            self.run.emit(TurnEvent::Steered { id, message }, None);
        }
    }

    fn usage(&mut self, usage: Option<Usage>, stage: ModelStage) {
        if let Some(usage) = usage {
            self.run.emit(
                TurnEvent::Usage {
                    input_tokens: usage.input_tokens,
                    output_tokens: usage.output_tokens,
                    cached_input_tokens: usage.cached_input_tokens,
                    cache_write_tokens: usage.cache_write_tokens,
                    cost_usd: usage.cost_usd,
                    stage,
                },
                None,
            );
        }
    }

    async fn call(
        &mut self,
        calls: &[FunctionCall],
    ) -> Result<Vec<(String, Option<String>)>, &'static str> {
        self.hold_desktop(calls).await?;
        let prepared = prepare(
            self.tools,
            (
                self.memories,
                self.skills,
                self.collaboration,
                self.connections,
            ),
            calls,
            (self.turn.task, self.turn.talk_only),
        );
        let mut running = FuturesUnordered::new();
        let mut unfinished = Vec::new();
        for (index, (id, name, input, call)) in prepared.into_iter().enumerate() {
            let span = tracing::info_span!("tool_call", tool = %name, call = %id);
            self.journal(TurnEvent::ToolCall { id, name, input })?;
            unfinished.push(id);
            running.push(async move { (index, id, call.await) }.instrument(span));
        }
        let mut outputs = vec![(String::new(), None); calls.len()];
        let mut succeeded = vec![false; calls.len()];
        let mut cancel = self.cancel.clone();
        while !running.is_empty() {
            tokio::select! {
                Some((index, id, outcome)) = running.next() => {
                    unfinished.retain(|other| *other != id);
                    outputs[index] = model_output(&outcome);
                    succeeded[index] = matches!(outcome, Outcome::Exited { code: Some(0), .. });
                    self.journal(TurnEvent::ToolResult { id, outcome })?;
                }
                _ = cancel.wait_for(|cancelled| *cancelled) => break,
            }
        }
        // Dropping the unfinished calls kills their process groups before their output is read.
        drop(running);
        for id in unfinished {
            let output = self
                .tools
                .map(|tools| tools.preview(id))
                .unwrap_or_default();
            let outcome = Outcome::Stopped {
                reason: "cancelled".into(),
                output,
            };
            self.journal(TurnEvent::ToolResult { id, outcome })?;
        }
        if *cancel.borrow() {
            return Err("cancelled");
        }
        self.check.ran(calls, &succeeded);
        self.work.ran(calls, &succeeded, &outputs);
        Ok(outputs)
    }

    async fn hold_desktop(&mut self, calls: &[FunctionCall]) -> Result<(), &'static str> {
        let Some(tools) = self.tools else {
            return Ok(());
        };
        // A delegated task is refused these calls, so it has nothing to wait for.
        if self.desktop.is_some()
            || self.turn.task
            || !calls.iter().any(|call| on_desktop(tools, call))
        {
            return Ok(());
        }
        let mut cancel = self.cancel.clone();
        tokio::select! {
            held = tools.desktop() => self.desktop = Some(held),
            _ = cancel.wait_for(|cancelled| *cancelled) => return Err("cancelled"),
        }
        Ok(())
    }

    fn journal(&mut self, event: TurnEvent) -> Result<(), &'static str> {
        self.run
            .journaled(self.store, event)
            .map_err(|_| "journal_unavailable")
    }

    async fn extract(&mut self, context: &Context) -> Result<(), &'static str> {
        let Some(prompt) = self.memories.extraction().filter(|_| !self.turn.talk_only) else {
            return Ok(());
        };
        let mut messages = context.messages.clone();
        messages.push(Message::User(prompt));
        let request = Request {
            messages: &messages,
            tools_disabled: true,
            ..context.request(self.turn, self.max_output_tokens)
        };
        match self.step(&request, false).await {
            Ok((reply, usage)) => {
                self.usage(usage, ModelStage::Memory);
                self.memories.extracted(&reply.text);
                Ok(())
            }
            Err("cancelled") => Err("cancelled"),
            Err(_) => {
                eprintln!("Memory extraction failed; the turn completes without it");
                Ok(())
            }
        }
    }

    async fn compact(&mut self, context: &mut Context) {
        let messages = context.summarizing();
        let request = Request {
            messages: &messages,
            tools_disabled: true,
            ..context.request(self.turn, self.max_output_tokens)
        };
        let Ok((reply, usage)) = self.step(&request, false).await else {
            return keep_context();
        };
        self.usage(usage, ModelStage::Summary);
        let summary = TurnEvent::Summary {
            text: reply.text.clone(),
        };
        if reply.cut_off || !reply.calls.is_empty() || !fits(&summary) {
            return keep_context();
        }
        self.run.emit(summary, None);
        let sandbox = self.tools.filter(|_| self.turn.meeting.is_none());
        let notes = self.work.restored(sandbox.map(Registry::sandbox)).await;
        context.compacted(&reply.text, self.turn, notes);
    }
}

/// Replies cut off at the output limit in a row; the model is asked to go on a bounded number of times.
#[derive(Default)]
struct CutOff {
    times: u32,
    said: String,
}

impl CutOff {
    const MOST: u32 = 3;

    fn go_on(&mut self, messages: &mut Vec<Message>, reply: Reply) -> bool {
        self.times += 1;
        self.said.push_str(&reply.text);
        // Anthropic refuses assistant text that is only whitespace.
        if !reply.text.trim().is_empty() {
            messages.push(Message::Assistant(reply));
        }
        messages.push(Message::User(CUT_OFF.into()));
        self.times < Self::MOST
    }

    /// What the cut-off replies said leads the next whole one, so the answer reads as one.
    fn joined(&mut self, text: &str) -> String {
        self.times = 0;
        std::mem::take(&mut self.said) + text
    }
}

fn stage_of(asked: bool) -> ModelStage {
    if asked {
        ModelStage::Review
    } else {
        ModelStage::Reply
    }
}

fn keep_context() {
    eprintln!("Context compaction failed; keeping the previous context");
}

fn backoff(error: &Error, attempt: u32) -> Option<Duration> {
    if !error.retryable() || attempt >= ATTEMPTS {
        return None;
    }
    // Jitter keeps agents sharing a connection from retrying in lockstep.
    let jitter = Duration::from_millis(u64::from(Uuid::new_v4().as_bytes()[0]) * 2);
    let delay = error
        .retry_after()
        .unwrap_or(Duration::from_secs(1 << (attempt - 1)))
        + jitter;
    (delay <= LONGEST_WAIT).then_some(delay)
}

fn fits(event: &TurnEvent) -> bool {
    serde_json::to_vec(event).is_ok_and(|encoded| encoded.len() <= EVENT_BYTES)
}

fn done(response: String, memories: Vec<cubebot_protocol::runtime::MemoryChange>) -> TurnEvent {
    let done = TurnEvent::Done { response, memories };
    if fits(&done) {
        done
    } else {
        failed("provider_invalid_response")
    }
}

/// A call that cannot run is still recorded and answers the model with why, so it can correct the call while the rest of the response runs.
#[allow(clippy::type_complexity)]
fn prepare<'a>(
    tools: Option<&'a Registry>,
    (memories, skills, collaboration, connections): Knowledge<'a>,
    calls: &[FunctionCall],
    lanes: (bool, bool),
) -> Vec<(Uuid, String, serde_json::Value, crate::tools::Running<'a>)> {
    calls
        .iter()
        .map(|call| {
            let id = Uuid::new_v4();
            let parsed = serde_json::from_str(&call.arguments);
            let running = match &parsed {
                Ok(input) => lane(lanes, tools, &call.name, input)
                    .map_err(String::from)
                    .and_then(|()| {
                        memories
                            .call(&call.name, input)
                            .or_else(|| skills.call(&call.name, id, input, tools))
                            .or_else(|| collaboration.call(&call.name, id, input))
                            .or_else(|| connections.call(&call.name, id, input, tools))
                            .unwrap_or_else(|| {
                                tools
                                    .ok_or_else(|| "no tool has this name".to_owned())
                                    .and_then(|tools| tools.call(&call.name, id, input))
                            })
                    }),
                Err(error) => Err(format!("arguments are not valid JSON: {error}")),
            };
            let running = running.unwrap_or_else(|reason| {
                Box::pin(async move {
                    Outcome::Exited {
                        code: None,
                        output: format!("The call was not run: {reason}."),
                    }
                })
            });
            let input = parsed.unwrap_or_else(|_| call.arguments.clone().into());
            let input = crate::collaboration::redacted(&call.name, input);
            (id, call.name.clone(), input, running)
        })
        .collect()
}

fn on_desktop(tools: &Registry, call: &FunctionCall) -> bool {
    crate::collaboration::drives_desktop(&call.name)
        || tools.computer(&call.name)
        || (call.name.starts_with("browser_")
            && serde_json::from_str::<serde_json::Value>(&call.arguments)
                .is_ok_and(|input| input["session"] == "main"))
}

fn lane(
    (task, talk_only): (bool, bool),
    tools: Option<&Registry>,
    name: &str,
    input: &serde_json::Value,
) -> Result<(), &'static str> {
    if talk_only {
        return Err("this request offers no tools");
    }
    if !task {
        return Ok(());
    }
    if crate::collaboration::drives_desktop(name) || tools.is_some_and(|tools| tools.computer(name))
    {
        return Err("a delegated task cannot control the desktop");
    }
    if name.starts_with("browser_") && input["session"] == "main" {
        return Err(
            "a delegated task cannot use the main browser session; name a session for the task",
        );
    }
    Ok(())
}

fn model_output(outcome: &Outcome) -> (String, Option<String>) {
    match outcome {
        Outcome::Screenshot { output, image } => (output.clone(), Some(image.clone())),
        Outcome::Exited {
            code: Some(code),
            output,
        } => (format!("Exit status {code}.\n\n{output}"), None),
        _ => (serde_json::to_string(outcome).unwrap_or_default(), None),
    }
}

fn failed(code: &str) -> TurnEvent {
    TurnEvent::Error { code: code.into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_that_use_what_lanes_share_hold_the_desktop() {
        let tools = Registry::with_desktop();
        let call = |name: &str, arguments: &str| FunctionCall {
            call_id: "call".into(),
            name: name.into(),
            arguments: arguments.into(),
        };
        for shared in [
            call("computer", "{}"),
            call("request_login", "{}"),
            call("vault_fill", "{}"),
            call("browser_read", r#"{"session":"main"}"#),
        ] {
            assert!(on_desktop(&tools, &shared), "{}", shared.name);
        }
        for own in [
            call("bash", "{}"),
            call("browser_read", r#"{"session":"research"}"#),
            call("browser_read", "not json"),
        ] {
            assert!(!on_desktop(&tools, &own), "{}", own.name);
        }
    }

    #[tokio::test]
    async fn a_task_lane_cannot_ask_for_a_login() {
        let knowledge = (
            Memories::new(None),
            Skills::new(None, Uuid::nil()),
            Collaboration::new(None, Uuid::nil(), Default::default()),
            Connections::new(None, &[]),
        );
        let call = FunctionCall {
            call_id: "call".into(),
            name: "request_login".into(),
            arguments: r#"{"site":"github.com","reason":"read"}"#.into(),
        };
        let prepared = prepare(
            None,
            (&knowledge.0, &knowledge.1, &knowledge.2, &knowledge.3),
            &[call],
            (true, false),
        );
        let (_, _, _, running) = prepared.into_iter().next().unwrap();
        let Outcome::Exited { output, .. } = running.await else {
            panic!("a refusal is an exited outcome");
        };
        assert_eq!(
            output,
            "The call was not run: a delegated task cannot control the desktop."
        );
    }

    #[tokio::test]
    async fn a_task_lane_cannot_drive_the_main_browser_session() {
        let knowledge = (
            Memories::new(None),
            Skills::new(None, Uuid::nil()),
            Collaboration::new(None, Uuid::nil(), Default::default()),
            Connections::new(None, &[]),
        );
        let call = |session: &str| FunctionCall {
            call_id: "call".into(),
            name: "browser_navigate".into(),
            arguments: format!(r#"{{"session":"{session}","url":"https://example.com"}}"#),
        };
        let calls = [call("main"), call("research")];
        let knowledge = (&knowledge.0, &knowledge.1, &knowledge.2, &knowledge.3);
        let mut prepared = prepare(None, knowledge, &calls, (true, false)).into_iter();
        let outputs = [
            prepared.next().unwrap().3.await,
            prepared.next().unwrap().3.await,
        ];
        let [
            Outcome::Exited { output: main, .. },
            Outcome::Exited { output: own, .. },
        ] = outputs
        else {
            panic!("refusals are exited outcomes");
        };
        assert!(main.contains("main browser session"), "{main}");
        assert_eq!(own, "The call was not run: no tool has this name.");
    }

    #[tokio::test]
    async fn a_talk_only_turn_offers_no_tools_and_runs_none() {
        let mut turn: Turn = serde_json::from_value(serde_json::json!({
            "turn": Uuid::nil(), "sequence": 1, "message": "hi", "instructions": "",
            "provider": "anthropic", "model": "m", "api_key": "k", "context_window": 1000,
            "summary": null, "history": [], "prior": [], "knowledge_base": true,
            "team_manager": true, "creates": true, "broadcast": true,
        }))
        .unwrap();
        let connections = Connections::new(None, &[]);
        let registry = Registry::with_desktop();
        assert!(!offered(&turn, Some(&registry), &connections, true).is_empty());
        turn.talk_only = true;
        assert!(offered(&turn, Some(&registry), &connections, true).is_empty());
        let knowledge = (
            Memories::new(None),
            Skills::new(None, Uuid::nil()),
            Collaboration::new(None, Uuid::nil(), Default::default()),
            connections,
        );
        let call = FunctionCall {
            call_id: "call".into(),
            name: "remember".into(),
            arguments: r#"{"content":"the guest's claim","memory":null,"revision":null}"#.into(),
        };
        let prepared = prepare(
            Some(&registry),
            (&knowledge.0, &knowledge.1, &knowledge.2, &knowledge.3),
            &[call],
            (false, true),
        );
        let (_, _, _, running) = prepared.into_iter().next().unwrap();
        let Outcome::Exited { output, .. } = running.await else {
            panic!("a refusal is an exited outcome");
        };
        assert_eq!(
            output,
            "The call was not run: this request offers no tools."
        );
        assert!(knowledge.0.take().is_empty());
    }

    #[test]
    fn rare_tools_wait_behind_find_tools_only_where_the_provider_defers() {
        let turn: Turn = serde_json::from_value(serde_json::json!({
            "turn": Uuid::nil(), "sequence": 1, "message": "hi", "instructions": "",
            "provider": "anthropic", "model": "m", "api_key": "k", "context_window": 1000,
            "summary": null, "history": [], "prior": [], "knowledge_base": true,
            "team_manager": true, "creates": true,
        }))
        .unwrap();
        let registry = Registry::with_desktop();
        let connections = Connections::new(None, &[]);
        let tools = offered(&turn, Some(&registry), &connections, true);
        let held = |name: &str| {
            tools
                .iter()
                .find(|tool| tool.name == name)
                .unwrap()
                .deferred
        };
        for rare in [
            "routine_create",
            "app_register",
            "kb_write",
            "vault_list",
            "team_member",
            "agent_create",
            "wake_set",
            "skill_create",
        ] {
            assert!(held(rare), "{rare}");
        }
        for core in [
            "remember",
            "kb_search",
            "kb_read",
            "load_skill",
            "send_message",
            "request_attention",
            crate::connections::FIND,
        ] {
            assert!(!held(core), "{core}");
        }
        let found = connections.search("schedule a routine");
        assert!(found.iter().any(|tool| tool.name == "routine_create"));
        assert!(found.iter().all(|tool| tool.deferred));
    }

    #[test]
    fn a_provider_without_deferral_is_sent_the_core_and_find_tools_only() {
        let turn: Turn = serde_json::from_value(serde_json::json!({
            "turn": Uuid::nil(), "sequence": 1, "message": "hi", "instructions": "",
            "provider": "openai", "model": "m", "api_key": "k", "context_window": 1000,
            "summary": null, "history": [], "prior": [], "knowledge_base": true,
            "team_manager": true, "creates": true,
        }))
        .unwrap();
        let connections = Connections::new(None, &[]);
        let plain = offered(&turn, Some(&Registry::with_desktop()), &connections, false);
        let names: Vec<&str> = plain.iter().map(|tool| tool.name.as_str()).collect();
        assert!(plain.iter().all(|tool| !tool.deferred));
        assert!(names.contains(&crate::connections::FIND) && names.contains(&"kb_search"));
        assert!(!names.contains(&"routine_create") && !names.contains(&"kb_write"));
        assert!(
            connections
                .search("schedule a routine")
                .iter()
                .any(|tool| tool.name == "routine_create")
        );
    }

    #[test]
    fn mcp_server_tools_load_on_demand() {
        assert!(on_demand("files__read") && on_demand("routine_create"));
        assert!(!on_demand("bash") && !on_demand("kb_search"));
    }

    #[test]
    fn meeting_screen_is_offered_only_in_a_meeting_turn_with_a_desktop_and_tools() {
        let mut turn: Turn = serde_json::from_value(serde_json::json!({
            "turn": Uuid::nil(), "sequence": 1, "message": "hi", "instructions": "",
            "provider": "anthropic", "model": "m", "api_key": "k", "context_window": 1000,
            "summary": null, "history": [], "prior": [],
        }))
        .unwrap();
        let connections = Connections::new(None, &[]);
        let desktop = Registry::with_desktop();
        let offers = |turn: &Turn, registry: Option<&Registry>| {
            offered(turn, registry, &connections, false)
                .iter()
                .any(|tool| tool.name == "meeting_screen")
        };
        assert!(!offers(&turn, Some(&desktop)));
        turn.meeting = Some(Uuid::nil());
        assert!(offers(&turn, Some(&desktop)));
        assert!(!offers(&turn, None));
        turn.talk_only = true;
        assert!(!offers(&turn, Some(&desktop)));
    }

    #[test]
    fn a_failed_record_leaves_the_recovery_sequences_of_open_calls_free() {
        let root = std::env::temp_dir().join(format!("cubebot-run-{}", Uuid::new_v4()));
        let store = Mutex::new(Store::open(&root).unwrap());
        let (events, _received) = tokio::sync::mpsc::unbounded_channel();
        let mut run = Run {
            turn: Uuid::new_v4(),
            next: 1,
            events,
            open: 0,
        };
        let call = |name: String| TurnEvent::ToolCall {
            id: Uuid::new_v4(),
            name,
            input: serde_json::json!({}),
        };
        run.journaled(&store, call("bash".into())).unwrap();
        let oversized = call("x".repeat(crate::journal::MAX_PAYLOAD));
        assert!(run.journaled(&store, oversized).is_err());
        let error = run.emit(failed("journal_unavailable"), None);
        let pending = store.lock().unwrap().pending().unwrap();
        let uncertain = pending.last().unwrap().0.sequence;
        assert!(error.sequence > uncertain, "{} {uncertain}", error.sequence);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn backoff_honours_retry_after_and_stays_bounded() {
        let transient = Error::Transient(None);
        let first = backoff(&transient, 1).unwrap();
        assert!(first >= Duration::from_secs(1) && first < Duration::from_millis(1600));
        assert!(backoff(&transient, 3).unwrap() >= Duration::from_secs(4));
        assert!(backoff(&transient, ATTEMPTS).is_none());
        let hinted = backoff(&Error::Transient(Some(Duration::from_secs(7))), 1).unwrap();
        assert!(hinted >= Duration::from_secs(7) && hinted < Duration::from_secs(8));
        assert!(backoff(&Error::Transient(Some(Duration::from_secs(600))), 1).is_none());
        for error in [
            Error::Rejected,
            Error::Unavailable,
            Error::InvalidResponse(None),
        ] {
            assert!(backoff(&error, 1).is_none());
        }
    }

    #[test]
    fn the_third_cut_off_in_a_row_stops_and_blank_text_is_not_replayed() {
        let said = |text: &str| Reply {
            text: text.into(),
            calls: Vec::new(),
            native: serde_json::Value::Null,
            cut_off: true,
        };
        let mut cut = CutOff::default();
        let mut messages = Vec::new();
        assert!(cut.go_on(&mut messages, said("Hel")));
        assert!(cut.go_on(&mut messages, said("\n\n")));
        assert!(!cut.go_on(&mut messages, said("lo")));
        let assistant = |message: &Message| matches!(message, Message::Assistant(_));
        assert_eq!(messages.iter().filter(|m| assistant(m)).count(), 2);
        assert_eq!(messages.len(), 5);
        assert_eq!(cut.joined("!"), "Hel\n\nlo!");
        assert!(cut.go_on(&mut messages, said("again")));
    }

    #[test]
    fn a_response_past_the_ledger_bound_is_refused() {
        assert_eq!(
            done("ok".into(), Vec::new()),
            TurnEvent::Done {
                response: "ok".into(),
                memories: Vec::new(),
            }
        );
        assert_eq!(
            done("x".repeat(EVENT_BYTES), Vec::new()),
            failed("provider_invalid_response")
        );
    }
}
