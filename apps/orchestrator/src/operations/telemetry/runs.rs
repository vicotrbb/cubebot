//! One trace per agent run, built from the turn events the run left behind, in the shape of the
//! OpenTelemetry GenAI conventions: an `invoke_agent` span over `chat` and `execute_tool` spans.
//! The agent reports a model call only when it ends, so a `chat` span starts at the event before.
use cubebot_protocol::{runtime::TurnEvent, terminal::Outcome};
use opentelemetry::{
    Context, KeyValue, global,
    metrics::{Counter, Histogram},
    trace::{Span, SpanBuilder, SpanKind, Status, TraceContextExt, Tracer},
};
use serde_json::json;
use sqlx::PgPool;
use std::{
    collections::HashMap,
    sync::{OnceLock, atomic::Ordering},
    time::{Duration, SystemTime},
};
use uuid::Uuid;

/// The most text one attribute carries; a tool can print megabytes.
const CLIP: usize = 32 * 1024;
const TOOL_BUCKETS: [f64; 13] = [
    0.01, 0.05, 0.1, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0,
];
const RUN_BUCKETS: [f64; 11] = [
    1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
];

pub struct Run {
    pub turn: Uuid,
    pub agent: Uuid,
    pub agent_name: String,
    pub message: String,
    pub provider: String,
    pub model: String,
    /// Microseconds since the epoch, like every `at`.
    pub started: i64,
    pub steps: Vec<Step>,
}

pub struct Step {
    pub at: i64,
    pub cost: Option<f64>,
    pub event: TurnEvent,
}

struct Instruments {
    input: Counter<u64>,
    output: Counter<u64>,
    cache_read: Counter<u64>,
    cache_write: Counter<u64>,
    cost: Counter<f64>,
    tool: Histogram<f64>,
    run: Histogram<f64>,
}

fn instruments() -> &'static Instruments {
    static INSTRUMENTS: OnceLock<Instruments> = OnceLock::new();
    INSTRUMENTS.get_or_init(|| {
        let meter = global::meter(super::SCOPE);
        let tokens = |name: &'static str, description: &'static str| {
            meter
                .u64_counter(name)
                .with_unit("{token}")
                .with_description(description)
                .build()
        };
        let seconds = |name: &'static str, description: &'static str, buckets: &[f64]| {
            meter
                .f64_histogram(name)
                .with_unit("s")
                .with_description(description)
                .with_boundaries(buckets.to_vec())
                .build()
        };
        Instruments {
            input: tokens(
                "gen_ai.client.inference.usage.input_tokens",
                "Input tokens used, cached ones included.",
            ),
            output: tokens(
                "gen_ai.client.inference.usage.output_tokens",
                "Output tokens used, reasoning included.",
            ),
            cache_read: tokens(
                "gen_ai.client.inference.usage.cache_read.input_tokens",
                "Input tokens served from the provider's cache.",
            ),
            cache_write: tokens(
                "gen_ai.client.inference.usage.cache_write.input_tokens",
                "Input tokens written to the provider's cache.",
            ),
            cost: meter
                .f64_counter("cubebot.usage.cost")
                .with_unit("{USD}")
                .with_description("Estimated cost of model calls.")
                .build(),
            tool: seconds(
                "cubebot.tool.duration",
                "Duration of an agent's tool calls.",
                &TOOL_BUCKETS,
            ),
            run: seconds(
                "cubebot.agent.run.duration",
                "Duration of an agent's runs, from taking a turn to its reply or error.",
                &RUN_BUCKETS,
            ),
        }
    })
}

/// Exports the run that `event` just ended, once the ledger took it. Never delays the caller.
pub(crate) fn recorded(
    pool: &PgPool,
    turn: Uuid,
    sequence: u64,
    event: &TurnEvent,
    accepted: bool,
) {
    let exporting =
        super::TRACED.load(Ordering::Relaxed) || super::MEASURED.load(Ordering::Relaxed);
    let ended = matches!(event, TurnEvent::Done { .. } | TurnEvent::Error { .. });
    if !(exporting && accepted && ended) {
        return;
    }
    let pool = pool.clone();
    tokio::spawn(async move {
        match read(&pool, turn, sequence as i64).await {
            Ok(Some(run)) => emit(&global::tracer(super::SCOPE), &run),
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, %turn, "agent run not exported as telemetry"),
        }
    });
}

pub async fn read(pool: &PgPool, turn: Uuid, sequence: i64) -> Result<Option<Run>, sqlx::Error> {
    let head = sqlx::query!(
        r#"
        SELECT a.id AS agent, a.name, t.message, t.provider, t.model,
            (extract(epoch FROM COALESCE(t.claimed_at, t.created_at)) * 1000000)::bigint AS "started!"
        FROM chat_turns t
        JOIN conversations c ON c.id=t.conversation_id
        JOIN agents a ON a.id=c.agent_id
        WHERE t.id=$1
        "#,
        turn,
    )
    .fetch_optional(pool)
    .await?;
    let Some(head) = head else {
        return Ok(None);
    };
    // A turn that waited and resumed has earlier runs; this one starts after their last event.
    let rows = sqlx::query!(
        r#"
        SELECT (extract(epoch FROM e.created_at) * 1000000)::bigint AS "at!",
            jsonb_set(e.payload, '{outcome,image}', '""', false) AS "payload!",
            u.cost_usd::float8 AS cost
        FROM turn_events e
        LEFT JOIN usage_events u ON u.turn_id=e.turn_id AND u.event_sequence=e.sequence
        WHERE e.turn_id=$1 AND e.sequence<=$2 AND e.payload->>'kind'<>'text_delta'
            AND e.sequence>COALESCE((
                SELECT max(p.sequence) FROM turn_events p
                WHERE p.turn_id=$1 AND p.sequence<$2 AND p.payload->>'kind' IN ('done','error')
            ), 0)
        ORDER BY e.sequence
        "#,
        turn,
        sequence,
    )
    .fetch_all(pool)
    .await?;
    let steps = rows
        .into_iter()
        .filter_map(|row| {
            let event = serde_json::from_value(row.payload).ok()?;
            Some(Step {
                at: row.at,
                cost: row.cost,
                event,
            })
        })
        .collect();
    Ok(Some(Run {
        turn,
        agent: head.agent,
        agent_name: head.name,
        message: head.message,
        provider: head.provider.unwrap_or_default(),
        model: head.model.unwrap_or_default(),
        started: head.started,
        steps,
    }))
}

fn time(micros: i64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_micros(micros.max(0) as u64)
}

fn seconds(from: i64, to: i64) -> f64 {
    (to - from).max(0) as f64 / 1_000_000.0
}

fn clip(text: &str) -> String {
    let mut end = CLIP.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// The conventions' name for a provider, where they have one.
fn provider(kind: &str) -> &str {
    match kind {
        "chatgpt" => "openai",
        "gemini" => "gcp.gemini",
        "grok" | "supergrok" => "x_ai",
        other => other,
    }
}

/// The Rust API has no structured span attributes, so messages are the conventions' JSON as text.
fn message(role: &str, text: &str) -> String {
    json!([{"role": role, "parts": [{"type": "text", "content": clip(text)}]}]).to_string()
}

/// The error a tool result stands for, and what it printed.
fn outcome(outcome: &Outcome) -> (Option<String>, &str) {
    match outcome {
        Outcome::Exited {
            code: Some(0),
            output,
        }
        | Outcome::Screenshot { output, .. } => (None, output),
        Outcome::Exited { output, .. } => (Some("nonzero_exit".into()), output),
        Outcome::Stopped { reason, output } => (Some(reason.replace(' ', "_")), output),
        Outcome::Uncertain => (Some("uncertain".into()), ""),
    }
}

struct Walk<'a, T: Tracer> {
    tracer: &'a T,
    cx: &'a Context,
    run: &'a Run,
    open: HashMap<Uuid, (T::Span, String, i64)>,
    /// The event before the one being read: where a model call began.
    cursor: i64,
    tokens: (u64, u64),
}

impl<T: Tracer> Walk<'_, T> {
    fn labels(&self) -> [KeyValue; 2] {
        [
            KeyValue::new("gen_ai.agent.name", self.run.agent_name.clone()),
            KeyValue::new("gen_ai.conversation.id", self.run.agent.to_string()),
        ]
    }

    fn step(&mut self, step: &Step) {
        match &step.event {
            TurnEvent::Usage { .. } => self.chat(step),
            TurnEvent::ToolCall { id, name, input } => {
                let mut attributes = vec![
                    KeyValue::new("gen_ai.operation.name", "execute_tool"),
                    KeyValue::new("gen_ai.tool.name", name.clone()),
                    KeyValue::new("gen_ai.tool.call.id", id.to_string()),
                    KeyValue::new("gen_ai.tool.type", "function"),
                    KeyValue::new("gen_ai.tool.call.arguments", clip(&input.to_string())),
                ];
                attributes.extend(self.labels());
                let span = SpanBuilder::from_name(format!("execute_tool {name}"))
                    .with_kind(SpanKind::Internal)
                    .with_start_time(time(step.at))
                    .with_attributes(attributes);
                let span = self.tracer.build_with_context(span, self.cx);
                self.open.insert(*id, (span, name.clone(), step.at));
            }
            TurnEvent::ToolResult { id, outcome } => self.answered(*id, outcome, step.at),
            TurnEvent::Done { response, .. } => self.cx.span().set_attribute(KeyValue::new(
                "gen_ai.output.messages",
                message("assistant", response),
            )),
            TurnEvent::Error { code } => {
                self.cx.span().set_status(Status::error(code.clone()));
                self.cx
                    .span()
                    .set_attribute(KeyValue::new("error.type", code.clone()));
            }
            other => self.noted(other, step.at),
        }
    }

    fn chat(&mut self, step: &Step) {
        let TurnEvent::Usage {
            input_tokens,
            output_tokens,
            cached_input_tokens,
            cache_write_tokens,
            stage,
            ..
        } = &step.event
        else {
            return;
        };
        let model = [
            KeyValue::new("gen_ai.operation.name", "chat"),
            KeyValue::new(
                "gen_ai.provider.name",
                provider(&self.run.provider).to_owned(),
            ),
            KeyValue::new("gen_ai.request.model", self.run.model.clone()),
            KeyValue::new("gen_ai.agent.name", self.run.agent_name.clone()),
        ];
        let mut attributes = model.to_vec();
        attributes.extend([
            KeyValue::new("gen_ai.conversation.id", self.run.agent.to_string()),
            KeyValue::new("gen_ai.usage.input_tokens", *input_tokens as i64),
            KeyValue::new("gen_ai.usage.output_tokens", *output_tokens as i64),
            KeyValue::new(
                "gen_ai.usage.cache_read.input_tokens",
                *cached_input_tokens as i64,
            ),
            KeyValue::new(
                "gen_ai.usage.cache_write.input_tokens",
                *cache_write_tokens as i64,
            ),
            KeyValue::new("cubebot.model.stage", stage.as_str()),
        ]);
        attributes.extend(
            step.cost
                .map(|cost| KeyValue::new("cubebot.usage.cost_usd", cost)),
        );
        let span = SpanBuilder::from_name(format!("chat {}", self.run.model))
            .with_kind(SpanKind::Client)
            .with_start_time(time(self.cursor))
            .with_attributes(attributes);
        self.tracer
            .build_with_context(span, self.cx)
            .end_with_timestamp(time(step.at));
        self.tokens.0 += input_tokens;
        self.tokens.1 += output_tokens;
        let mut labels = model.to_vec();
        labels.push(KeyValue::new("gen_ai.token.modality", "unknown"));
        let measured = instruments();
        measured.input.add(*input_tokens, &labels);
        measured.output.add(*output_tokens, &labels);
        measured.cache_read.add(*cached_input_tokens, &labels);
        measured.cache_write.add(*cache_write_tokens, &labels);
        measured.cost.add(step.cost.unwrap_or(0.0), &model);
    }

    fn answered(&mut self, id: Uuid, result: &Outcome, at: i64) {
        let Some((mut span, name, started)) = self.open.remove(&id) else {
            return;
        };
        let (error, output) = outcome(result);
        span.set_attribute(KeyValue::new("gen_ai.tool.call.result", clip(output)));
        self.ended(span, &name, error, (started, at));
    }

    fn ended(&self, mut span: T::Span, name: &str, error: Option<String>, (from, to): (i64, i64)) {
        let mut labels = vec![KeyValue::new("gen_ai.tool.name", name.to_owned())];
        if let Some(error) = error {
            span.set_status(Status::error(error.clone()));
            span.set_attribute(KeyValue::new("error.type", error.clone()));
            labels.push(KeyValue::new("error.type", error));
        }
        span.end_with_timestamp(time(to));
        instruments().tool.record(seconds(from, to), &labels);
    }

    /// What happened to the run between calls, as events on its span.
    fn noted(&self, event: &TurnEvent, at: i64) {
        let (name, detail) = match event {
            TurnEvent::Steered { message, .. } => ("cubebot.steered", clip(message)),
            TurnEvent::Summary { text } => ("cubebot.context_summarized", clip(text)),
            TurnEvent::Review { outcome } => (
                "cubebot.review",
                serde_json::to_value(outcome)
                    .ok()
                    .and_then(|outcome| outcome.as_str().map(str::to_owned))
                    .unwrap_or_default(),
            ),
            _ => return,
        };
        self.cx.span().add_event_with_timestamp(
            name,
            time(at),
            vec![KeyValue::new("cubebot.detail", detail)],
        );
    }

    fn finish(mut self, end: i64) {
        // A tool the run ended without hearing from.
        for (_, (span, name, started)) in std::mem::take(&mut self.open) {
            self.ended(span, &name, Some("no_result".into()), (started, end));
        }
        let failed = matches!(
            self.run.steps.last().map(|step| &step.event),
            Some(TurnEvent::Error { .. })
        );
        let span = self.cx.span();
        span.set_attributes([
            KeyValue::new("gen_ai.usage.input_tokens", self.tokens.0 as i64),
            KeyValue::new("gen_ai.usage.output_tokens", self.tokens.1 as i64),
        ]);
        span.end_with_timestamp(time(end));
        let mut labels = vec![KeyValue::new(
            "gen_ai.agent.name",
            self.run.agent_name.clone(),
        )];
        if failed {
            labels.push(KeyValue::new("error.type", "run_failed"));
        }
        instruments()
            .run
            .record(seconds(self.run.started, end), &labels);
    }
}

pub fn emit<T>(tracer: &T, run: &Run)
where
    T: Tracer,
    T::Span: Send + Sync + 'static,
{
    let Some(end) = run.steps.last().map(|step| step.at) else {
        return;
    };
    let root = SpanBuilder::from_name(format!("invoke_agent {}", run.agent_name))
        .with_kind(SpanKind::Internal)
        .with_start_time(time(run.started))
        .with_attributes([
            KeyValue::new("gen_ai.operation.name", "invoke_agent"),
            KeyValue::new("gen_ai.agent.id", run.agent.to_string()),
            KeyValue::new("gen_ai.agent.name", run.agent_name.clone()),
            KeyValue::new("gen_ai.conversation.id", run.agent.to_string()),
            KeyValue::new("gen_ai.provider.name", provider(&run.provider).to_owned()),
            KeyValue::new("gen_ai.request.model", run.model.clone()),
            KeyValue::new("gen_ai.input.messages", message("user", &run.message)),
            KeyValue::new("cubebot.turn.id", run.turn.to_string()),
        ]);
    // A root of its own: the request that posted the message ended long before the run did.
    let cx = Context::new().with_span(tracer.build_with_context(root, &Context::new()));
    let mut walk = Walk {
        tracer,
        cx: &cx,
        run,
        open: HashMap::new(),
        cursor: run.started,
        tokens: (0, 0),
    };
    for step in &run.steps {
        walk.step(step);
        walk.cursor = step.at;
    }
    walk.finish(end);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubebot_protocol::runtime::ModelStage;
    use opentelemetry::{Value, trace::TracerProvider};
    use opentelemetry_sdk::trace::{InMemorySpanExporter, SdkTracerProvider, SpanData};

    const SECOND: i64 = 1_000_000;

    fn usage(input: u64, output: u64) -> TurnEvent {
        TurnEvent::Usage {
            input_tokens: input,
            output_tokens: output,
            cached_input_tokens: 40,
            cache_write_tokens: 0,
            cost_usd: None,
            stage: ModelStage::Reply,
        }
    }

    fn exported(steps: Vec<(i64, TurnEvent)>) -> Vec<SpanData> {
        let exporter = InMemorySpanExporter::default();
        let provider = SdkTracerProvider::builder()
            .with_simple_exporter(exporter.clone())
            .build();
        let run = Run {
            turn: Uuid::from_u128(1),
            agent: Uuid::from_u128(2),
            agent_name: "Ada".into(),
            message: "Check the build".into(),
            provider: "chatgpt".into(),
            model: "gpt-5".into(),
            started: 100 * SECOND,
            steps: steps
                .into_iter()
                .map(|(at, event)| Step {
                    at: at * SECOND,
                    cost: Some(0.5),
                    event,
                })
                .collect(),
        };
        emit(&provider.tracer("test"), &run);
        exporter.get_finished_spans().unwrap()
    }

    fn attribute(span: &SpanData, key: &str) -> Option<Value> {
        let found = span.attributes.iter().find(|kv| kv.key.as_str() == key);
        found.map(|kv| kv.value.clone())
    }

    /// Two model calls, a tool that failed and one the run never heard back from.
    fn worked() -> Vec<SpanData> {
        let (ran, lost) = (Uuid::from_u128(7), Uuid::from_u128(8));
        let call = |id, name: &str| TurnEvent::ToolCall {
            id,
            name: name.into(),
            input: json!({"command": "cargo test"}),
        };
        let outcome = Outcome::Exited {
            code: Some(1),
            output: "2 failed".into(),
        };
        let done = TurnEvent::Done {
            response: "Two tests fail.".into(),
            memories: Vec::new(),
        };
        exported(vec![
            (103, usage(1000, 50)),
            (103, call(ran, "bash")),
            (109, TurnEvent::ToolResult { id: ran, outcome }),
            (112, usage(1200, 80)),
            (112, call(lost, "browser_open")),
            (120, done),
        ])
    }

    fn named<'a>(spans: &'a [SpanData], name: &str) -> &'a SpanData {
        spans.iter().find(|span| span.name == name).unwrap()
    }

    fn spent(span: &SpanData) -> (SystemTime, SystemTime) {
        (span.start_time, span.end_time)
    }

    #[test]
    fn a_run_becomes_an_agent_span_over_its_model_and_tool_calls() {
        let spans = worked();
        let root = named(&spans, "invoke_agent Ada");
        assert_eq!(spans.len(), 5);
        for span in spans.iter().filter(|span| span.name != root.name) {
            assert_eq!(span.span_context.trace_id(), root.span_context.trace_id());
            assert_eq!(span.parent_span_id, root.span_context.span_id());
        }
        assert_eq!(spent(root), (time(100 * SECOND), time(120 * SECOND)));
        let tokens = attribute(root, "gen_ai.usage.input_tokens");
        assert_eq!(tokens, Some(Value::I64(2200)));
        let provider = attribute(root, "gen_ai.provider.name");
        assert_eq!(provider, Some("openai".into()));
        let said = attribute(root, "gen_ai.output.messages").unwrap();
        assert!(said.as_str().contains("Two tests fail."), "{said}");

        // Each model call runs from the event before it to its usage report.
        let mut chats: Vec<_> = spans
            .iter()
            .filter(|span| span.name == "chat gpt-5")
            .collect();
        chats.sort_by_key(|span| span.start_time);
        assert_eq!(spent(chats[0]), (time(100 * SECOND), time(103 * SECOND)));
        assert_eq!(spent(chats[1]), (time(109 * SECOND), time(112 * SECOND)));
        let cached = attribute(chats[0], "gen_ai.usage.cache_read.input_tokens");
        assert_eq!(cached, Some(Value::I64(40)));
    }

    #[test]
    fn a_tool_span_carries_its_result_and_its_failure() {
        let spans = worked();
        let bash = named(&spans, "execute_tool bash");
        assert_eq!(spent(bash), (time(103 * SECOND), time(109 * SECOND)));
        assert_eq!(attribute(bash, "error.type"), Some("nonzero_exit".into()));
        let printed = attribute(bash, "gen_ai.tool.call.result");
        assert_eq!(printed, Some("2 failed".into()));
        let unanswered = named(&spans, "execute_tool browser_open");
        let error = attribute(unanswered, "error.type");
        assert_eq!(error, Some("no_result".into()));
        assert_eq!(unanswered.end_time, time(120 * SECOND));
    }

    #[test]
    fn a_failed_run_is_an_error_and_long_text_is_clipped() {
        let long = "é".repeat(CLIP);
        let spans = exported(vec![
            (
                101,
                TurnEvent::Steered {
                    id: Uuid::from_u128(3),
                    message: long,
                },
            ),
            (
                102,
                TurnEvent::Error {
                    code: "provider_unavailable".into(),
                },
            ),
        ]);
        let [root] = spans.as_slice() else {
            panic!("one span, the run")
        };
        assert_eq!(root.status, Status::error("provider_unavailable"));
        assert_eq!(
            attribute(root, "error.type"),
            Some("provider_unavailable".into())
        );
        let steered = &root.events.events[0];
        assert_eq!(steered.name, "cubebot.steered");
        assert_eq!(steered.attributes[0].value.as_str().len(), CLIP);
        assert!(exported(Vec::new()).is_empty());
    }
}
