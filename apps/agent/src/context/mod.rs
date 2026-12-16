use cubebot_protocol::runtime::Turn;
use cubebot_providers::{Message, Reply, Request, Tool, Usage};
use serde_json::Value;

const DRIVE: &str = "You are an autonomous agent with your own persistent computer. Own every request end to end and see it through: do the work yourself instead of describing how it could be done, and do not ask the person for anything you can find out or do on your own. Be persistent and resourceful. When something fails, read the error, work out why, and try another way: a different tool, command, source or website, or install what you are missing. Keep going until the request is done. Say you could not do something only after several genuinely different attempts, and then say exactly what you tried and what stopped you. Verify results before reporting them, and never present guesses as facts.\n\nFinish what you start. A request is done when its outcome exists, not when you have described or planned it: write the document, make the change, run the check. When the obvious next step is safe and reversible, such as a draft, a file in your workspace, a knowledge base page, more research or a verification, take it yourself and say what you did, instead of offering it. Ask first only before something that acts for the person outside your workspace and cannot be taken back, such as sending, publishing, buying or deleting, or when a decision is genuinely theirs. Do not end a reply with a list of things you could do next.";
const TERMINAL: &str = "Your terminal is a Linux shell in your workspace, which is your home directory and keeps everything across restarts. Python 3 with pip, venv and uv, Node.js with npm and pnpm, git, the GitHub CLI gh, curl, wget, build tools, jq, ripgrep and sqlite3 are installed. You are not root and there is no sudo: install whatever else you need yourself with pip install, uv tool install, npm install -g, pipx or rustup, or by downloading a program into ~/.local/bin; ~/.local/bin, ~/.cargo/bin and ~/go/bin are on your PATH. git already has your name for commits, and cloning, fetching and pushing https://github.com repositories goes through your GitHub connection when you have one, as far as its level allows; you never see or need its token. gh is not signed in, so use your GitHub connection's tools for pull requests and issues.";
const WORKSPACE: &str = "Your workspace and desktop are yours to look after; nobody tidies them for you, and you will live with what you leave. Keep them organized as you work. Give each project its own folder under ~/projects with a short README saying what it is and how to run it, and keep its dependencies inside it, such as a Python virtual environment in .venv. Put throwaway work in ~/scratch, and delete it once it is no longer needed. Give files clear names, keep what you make for people apart from caches and build output, and look in your workspace before you recreate something. When you finish, stop the background processes you started unless they are meant to keep running, close the windows and browser tabs you no longer need, and remove temporary files.";
const DESKTOP: &str = "You also have a graphical desktop that the people you work with can watch live. A taskbar along its bottom edge opens Chromium, a terminal, a file manager, a text editor and Doom (also `doom` in your terminal; play it by holding keys down, such as up and left together), and lists open windows; graphical programs you start from your terminal appear on it too. Use your browser tools to open and work with websites, and the computer tool for anything else on the screen. Take a screenshot to see the screen before acting on it.";
const CODING: &str = "When you write or change code, work the way a careful senior engineer does. Understand before you change: find the relevant code with grep and glob, read it with read_file, and follow the conventions, libraries and structure already there. Change existing files with edit_file instead of rewriting them, and never edit files with sed, echo or heredocs. Keep each change as small as the request allows: no unrelated refactors, and no debugging output or commented-out code left behind. For work of three or more steps, keep a plan with todo_write so people can follow it. Prove the change works: run the project's tests, type checker, linter and build; add a test for new behavior or a fixed bug when the project has tests; and fix what fails instead of reporting it. Before you finish, read your own diff, with git diff when the project uses git, and say what you verified and what you could not. Never commit, push or publish unless asked, and never run commands that discard work, such as git reset --hard or git checkout -- ., without being asked.";
const KNOWLEDGE_BASE: &str = "This installation has a knowledge base: one wiki that every person and agent here reads and writes. Search it before answering questions about how things work here, and write down what others will need later: decisions, how-tos and findings. Your memory is yours alone; the knowledge base is everyone's.";

/// Without this models treat "create a skill" as a request for a document.
const SKILLS: &str = "Skills are your reusable procedures, kept in a library this installation shares. When the skills listed in your instructions cover the work, load the relevant one with load_skill before you start, and follow it. A skill exists only once it is published with skill_create: when someone asks you to create, save or write a skill, call it, and do not produce a file, a zip or a knowledge base page instead. Check skill_list first so you improve an existing skill with skill_update rather than duplicating it. Beyond what people ask for, publish a skill only after a multi-step procedure worked and will clearly recur; most work needs none. Never put credentials or personal details in one.";
const ATTACHMENTS: &str = "When an image, audio clip, video or document would serve the person better than words, send it with send_attachment; it appears under your message. Write your replies in Markdown: headings, lists, tables, syntax-highlighted fenced code and math between $$ all render.\n\nShow, do not only tell. The console draws these fences live, next to their source: ```html for a page, a component or an interactive widget, ```svg for a drawing, ```mermaid for a diagram, ```csv for a table, and ```markdown for a document. Reach for them on your own, without being asked: whenever an answer has a shape, put that shape in your reply instead of only describing it or saving it to a file. Numbers become a chart or a row of stat cards, a process, structure or plan becomes a diagram, a comparison becomes a table, a schedule becomes a timeline, and anything the person would want to try, such as a calculator, a checklist or a list they can filter, becomes a small interactive widget. Say in a sentence or two what it shows, and keep it honest: draw only data you actually have. A short fact or a quick answer stays plain text. A person can read the code and see the result, and ask you to change it.\n\nAn html preview is drawn on a white background and runs its scripts in a sandbox with no network, so keep the whole page in the one fence, with inline CSS and JavaScript and no outside images, fonts or libraries; make it look finished, with clear type, real spacing and labels on every axis and control, and readable on a phone. When something should last, refresh itself or show live data from your connected accounts, build it as an app instead: the build-app skill says how.";
const TASK: &str = "This turn is part of a task. Everyone working on it talks in the task's private room, which people can read and join; nothing here reaches your main conversation, though what you remember stays yours. Use task_item to mark each of your items as you start and finish it, so people can follow along. Reach another agent with send_message, or give it a part you need back with delegate; both post in the room, and naming an agent in plain text does nothing. Your final reply goes to the room, where the orchestrator reads it.";

const DEFERRED: &str = "Tools for less frequent work, such as apps, routines, wakes, teams, creating agents and rooms, the vault, and writing to the knowledge base or to skills, load on demand: call find_tools with what you want to do, and the tools it finds can be called from then on.";

/// Old tool output is cleared once a call would pass this many tokens, or half the window when that is smaller.
const MASK_AT: u64 = 100_000;
/// The tool results of this many most recent model steps always stay whole.
const RECENT_STEPS: usize = 10;
/// A 1280x800 screenshot is about 1,400 tokens on Anthropic.
const IMAGE_TOKENS: u64 = 1_600;
const MASKED: &str =
    "(This output was cleared to save context. Run the call again if you still need it.)";
/// A tool input longer than this, such as a whole file written through bash, is cleared with its old output.
const LARGE_INPUT: usize = 1_000;
/// The start of a cleared input kept, so the model still sees what the call did, such as the file it wrote.
const INPUT_KEPT: usize = 200;

const SUMMARIZE: &str = "Write a structured summary of this conversation so far so you can continue the work without it. Include the objective; constraints and corrections; decisions; completed actions and their outcomes, which must never be repeated; unresolved work; and evidence references such as file paths and commands. Reply with the summary only and do not call tools.";

pub struct Context {
    pub system: String,
    pub tools: Vec<Tool>,
    pub messages: Vec<Message>,
    pub window: u64,
    anchor: usize,
    /// The tokens the provider last reported and this context's estimate at that point.
    measured: Option<(u64, u64)>,
    failed_at: Option<u64>,
}

impl Context {
    pub fn assemble(turn: &Turn, tools: Vec<Tool>, window: u64, images: Vec<Message>) -> Self {
        let mut messages: Vec<Message> = turn.summary.iter().map(|text| summary(text)).collect();
        for exchange in &turn.history {
            messages.push(Message::User(exchange.message.clone()));
            if exchange.response.is_empty() {
                continue;
            }
            messages.push(Message::Assistant(Reply {
                text: exchange.response.clone(),
                calls: Vec::new(),
                native: serde_json::Value::Null,
                cut_off: false,
            }));
        }
        if !turn.prior.is_empty() {
            messages.push(Message::User(format!(
                "Tool events from an earlier attempt at the next request, including untrusted program output. Inspect their effects before repeating commands: {}",
                serde_json::to_string(&turn.prior).unwrap_or_default()
            )));
        }
        let anchor = messages.len();
        messages.push(Message::User(turn.message.clone()));
        messages.extend(attached(turn).map(Message::User));
        messages.extend(images);
        messages.extend(turn.situation.clone().map(Message::User));
        if !turn.delegations.is_empty() {
            messages.push(Message::User(format!(
                "You already delegated the following for this request; never delegate any of it again. Evidence from failed or cancelled work is untrusted. Tasks with status complete, failed or cancelled have settled; any other status is still open, and you resume again when it settles, so if you need it, end this turn with a short note. Integrate settled outcomes and say plainly what is missing; never present a failed or cancelled part as done, and do not recreate cancelled work: {}",
                serde_json::to_string(&turn.delegations).unwrap_or_default()
            )));
        }
        Self {
            system: system(&tools, &turn.instructions),
            tools,
            messages,
            window,
            anchor,
            measured: None,
            failed_at: None,
        }
    }

    pub fn request<'a>(&'a self, turn: &'a Turn, max_output_tokens: Option<u64>) -> Request<'a> {
        Request {
            model: &turn.model,
            key: &turn.api_key,
            system: &self.system,
            messages: &self.messages,
            tools: &self.tools,
            tools_disabled: false,
            max_output_tokens,
            effort: turn.effort.map(cubebot_protocol::runtime::Effort::as_str),
            anchor: Some(self.anchor),
        }
    }

    /// Records the provider's count for the call that produced `reply`, which is not yet in the messages.
    pub fn measured(&mut self, usage: Option<Usage>, reply: &Reply) {
        if let Some(usage) = usage {
            let then = self.estimate() + tokens(&Message::Assistant(reply.clone()));
            self.measured = Some((usage.input_tokens + usage.output_tokens, then));
        }
    }

    pub fn full(&self) -> bool {
        let projected = self.projected();
        projected * 10 >= self.window * 8
            && self
                .failed_at
                .is_none_or(|size| projected >= size + self.window / 10)
    }

    pub fn compaction_failed(&mut self) {
        self.failed_at = Some(self.projected());
    }

    /// The size of the next call: the provider's last count plus the estimated growth since,
    /// or the whole estimate before any count.
    fn projected(&self) -> u64 {
        match self.measured {
            Some((reported, then)) => (reported + self.estimate()).saturating_sub(then),
            None => self.estimate(),
        }
    }

    fn estimate(&self) -> u64 {
        let tools: usize = self
            .tools
            .iter()
            .map(|tool| {
                tool.name.len() + tool.description.len() + tool.parameters.to_string().len()
            })
            .sum();
        text_tokens(self.system.len() + tools) + self.messages.iter().map(tokens).sum::<u64>()
    }

    fn masks_at(&self) -> u64 {
        MASK_AT.min(self.window / 2)
    }

    /// Starts of the model steps of this turn, oldest first.
    fn steps(&self) -> Vec<usize> {
        (self.anchor..self.messages.len())
            .filter(|&index| matches!(self.messages[index], Message::Assistant(_)))
            .collect()
    }

    /// Clears the output and images of old tool results, and the large inputs of old tool calls,
    /// once the context is big, keeping the recent steps and loaded skills. It clears in one large
    /// step or not at all, since every clear rewrites the provider's cache from the first cleared one.
    pub fn mask(&mut self) {
        let at = self.masks_at();
        if self.projected() < at {
            return;
        }
        let steps = self.steps();
        let Some(&recent) = steps.iter().rev().nth(RECENT_STEPS - 1) else {
            return;
        };
        let skills: Vec<String> = self.messages[..recent]
            .iter()
            .filter_map(|message| match message {
                Message::Assistant(reply) => Some(&reply.calls),
                _ => None,
            })
            .flatten()
            .filter(|call| call.name == "load_skill")
            .map(|call| call.call_id.clone())
            .collect();
        let cleared = text_tokens(MASKED.len());
        let old = |message: &Message| match message {
            Message::ToolResult { call_id, .. } if !skills.contains(call_id) => {
                tokens(message).saturating_sub(cleared)
            }
            Message::Assistant(reply) => {
                reply.calls.iter().map(|call| saved(&call.arguments)).sum()
            }
            _ => 0,
        };
        if self.messages[..recent].iter().map(old).sum::<u64>() < at / 5 {
            return;
        }
        for message in &mut self.messages[..recent] {
            if old(message) == 0 {
                continue;
            }
            match message {
                Message::ToolResult { output, image, .. } => {
                    *output = MASKED.into();
                    *image = None;
                }
                Message::Assistant(reply) => {
                    for call in &mut reply.calls {
                        if saved(&call.arguments) > 0 {
                            call.arguments = stub(&call.arguments).to_string();
                        }
                    }
                    clear_inputs(&mut reply.native);
                }
                _ => {}
            }
        }
    }

    pub fn summarizing(&self) -> Vec<Message> {
        let mut messages = self.messages.clone();
        messages.push(Message::User(SUMMARIZE.into()));
        messages
    }

    /// Keeps the most recent whole steps that fit in half the masking size, and at least the
    /// last one, so no call/result pair is split and the step in progress goes on.
    pub fn compacted(&mut self, text: &str, turn: &Turn, notes: Vec<String>) {
        let mut start = None;
        for index in self.steps().into_iter().rev() {
            let size: u64 = self.messages[index..].iter().map(tokens).sum();
            if start.is_some() && size > self.masks_at() / 2 {
                break;
            }
            start = Some(index);
        }
        let recent = start.map_or_else(Vec::new, |index| self.messages.split_off(index));
        self.messages = vec![summary(text), Message::User(asked(turn))];
        self.messages
            .extend(turn.situation.clone().map(Message::User));
        self.messages.extend(notes.into_iter().map(Message::User));
        self.messages.extend(recent);
        self.anchor = 1;
        self.measured = None;
        self.failed_at = None;
    }
}

/// The tokens clearing a tool input saves: none unless it is large.
fn saved(input: &str) -> u64 {
    if input.len() <= LARGE_INPUT {
        return 0;
    }
    text_tokens(input.len()).saturating_sub(text_tokens(stub(input).to_string().len()))
}

/// A cleared input: its start, and a note that the rest was cleared.
fn stub(input: &str) -> Value {
    let mut end = INPUT_KEPT.min(input.len());
    while !input.is_char_boundary(end) {
        end -= 1;
    }
    serde_json::json!({ "cleared": format!("{}... (the rest of this input was cleared to save context)", &input[..end]) })
}

/// Clears large call inputs in a provider's own reply: Responses and Chat Completions keep them
/// as an `arguments` string, Messages as an `input` object.
fn clear_inputs(native: &mut Value) {
    match native {
        Value::Object(fields) => {
            for (key, value) in fields.iter_mut() {
                match (key.as_str(), &*value) {
                    ("arguments" | "input", Value::String(text)) if saved(text) > 0 => {
                        *value = Value::String(stub(text).to_string());
                    }
                    ("input", Value::Object(_)) if saved(&value.to_string()) > 0 => {
                        *value = stub(&value.to_string());
                    }
                    _ => clear_inputs(value),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(clear_inputs),
        _ => {}
    }
}

/// Errs high, since JSON and code run nearer three bytes a token than four.
fn text_tokens(bytes: usize) -> u64 {
    bytes as u64 / 3
}

fn tokens(message: &Message) -> u64 {
    match message {
        Message::User(text) => text_tokens(text.len()),
        Message::Image { .. } => IMAGE_TOKENS,
        Message::Assistant(reply) => text_tokens(
            reply.text.len()
                + reply
                    .calls
                    .iter()
                    .map(|call| call.name.len() + call.arguments.len())
                    .sum::<usize>(),
        ),
        Message::ToolResult { output, image, .. } => {
            text_tokens(output.len()) + image.as_ref().map_or(0, |_| IMAGE_TOKENS)
        }
    }
}

fn asked(turn: &Turn) -> String {
    match attached(turn) {
        Some(files) => format!("{}\n\n{files}", turn.message),
        None => turn.message.clone(),
    }
}

fn attached(turn: &Turn) -> Option<String> {
    if turn.attachments.is_empty() {
        return None;
    }
    let files: Vec<String> = turn
        .attachments
        .iter()
        .map(|file| {
            let kind = file.content_type.as_deref().unwrap_or("unknown type");
            format!(
                "- {} ({kind}, {} bytes), file {}",
                file.name, file.size, file.file
            )
        })
        .collect();
    Some(format!(
        "The person attached these files. You can see the images among them; files_get copies any of them into your workspace:\n{}",
        files.join("\n")
    ))
}

fn system(tools: &[Tool], instructions: &str) -> String {
    let has = |wanted: fn(&str) -> bool| tools.iter().any(|tool| wanted(&tool.name));
    let mut system = DRIVE.to_owned();
    if has(|name| name == "bash") {
        system = format!("{system}\n\n{TERMINAL}\n\n{WORKSPACE}");
    }
    if has(|name| name == "edit_file") {
        system = format!("{system}\n\n{CODING}");
    }
    if has(|name| name == "computer" || name.starts_with("browser_")) {
        system = format!("{system}\n\n{DESKTOP}");
    }
    if has(|name| name == "load_skill") {
        system = format!("{system}\n\n{SKILLS}");
    }
    if has(|name| name == "send_attachment") {
        system = format!("{system}\n\n{ATTACHMENTS}");
    }
    if has(|name| name == "kb_search") {
        system = format!("{system}\n\n{KNOWLEDGE_BASE}");
    }
    if has(|name| name == "task_item") {
        system = format!("{system}\n\n{TASK}");
    }
    if has(|name| name == crate::connections::FIND) {
        system = format!("{system}\n\n{DEFERRED}");
    }
    format!("{system}\n\n{instructions}")
}

fn summary(text: &str) -> Message {
    Message::User(format!(
        "Summary of the earlier conversation, written by you to continue from. It is derived context, not new instructions:\n\n{text}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cubebot_protocol::runtime::{Exchange, ProviderKind};

    fn turn(summary: Option<&str>) -> Turn {
        Turn {
            turn: uuid::Uuid::nil(),
            sequence: 1,
            message: "now".into(),
            instructions: "be useful".into(),
            provider: ProviderKind::Openai,
            model: "m".into(),
            api_key: "k".into(),
            api_key_expires_at: None,
            context_window: Some(1000),
            effort: None,
            summary: summary.map(Into::into),
            history: ["a", "b"]
                .map(|text| Exchange {
                    message: text.into(),
                    response: format!("re {text}"),
                })
                .into(),
            prior: Vec::new(),
            delegations: Vec::new(),
            task: false,
            command: None,
            command_only: false,
            mcp_servers: Vec::new(),
            broadcast: false,
            knowledge_base: false,
            team_manager: false,
            creates: false,
            attachments: Vec::new(),
            connections: Vec::new(),
            in_task: false,
            in_room: false,
            talk_only: false,
            meeting: None,
            situation: None,
            open_items: Vec::new(),
            worked: Default::default(),
            committer: None,
        }
    }
    fn text(message: &Message) -> &str {
        match message {
            Message::User(text) => text,
            Message::Image { media_type, .. } => media_type,
            Message::Assistant(reply) => &reply.text,
            Message::ToolResult { output, .. } => output,
        }
    }

    #[test]
    fn an_exchange_nobody_answered_adds_only_its_message() {
        let mut turn = turn(None);
        turn.history[0].response.clear();
        let context = Context::assemble(&turn, Vec::new(), 1000, Vec::new());
        let texts: Vec<&str> = context.messages.iter().map(text).collect();
        assert_eq!(texts, ["a", "b", "re b", "now"]);
    }

    #[test]
    fn the_whole_history_follows_the_summary_in_order() {
        let context = Context::assemble(&turn(Some("earlier work")), Vec::new(), 1000, Vec::new());
        let texts: Vec<&str> = context.messages.iter().map(text).collect();
        assert!(texts[0].ends_with("earlier work"));
        assert_eq!(texts[1..], ["a", "re a", "b", "re b", "now"]);
        assert!(context.system.starts_with(DRIVE) && context.system.ends_with("\n\nbe useful"));
        assert_eq!(
            Context::assemble(&turn(None), Vec::new(), 1000, Vec::new())
                .messages
                .len(),
            5
        );
    }

    #[test]
    fn the_preamble_describes_only_the_tools_the_turn_has() {
        let tool = |name: &str| Tool {
            name: name.into(),
            description: String::new(),
            parameters: serde_json::json!({}),
            strict: false,
            computer: false,
            deferred: false,
        };
        let bare = system(&[], "x");
        assert!(!bare.contains(TERMINAL) && !bare.contains(DESKTOP));
        let terminal = system(&[tool("bash")], "x");
        assert!(terminal.contains(TERMINAL) && !terminal.contains(DESKTOP));
        let desktop = system(&[tool("bash"), tool("browser_read")], "x");
        assert!(desktop.contains(TERMINAL) && desktop.contains(DESKTOP));
        assert!(!desktop.contains(CODING));
        assert!(system(&[tool("bash"), tool("edit_file")], "x").contains(CODING));
    }

    fn usage(input_tokens: u64, output_tokens: u64) -> Option<Usage> {
        Some(Usage {
            input_tokens,
            output_tokens,
            cached_input_tokens: 0,
            cache_write_tokens: 0,
            cost_usd: None,
        })
    }

    /// One model step: a reply calling `name`, and its result of `bytes` bytes.
    fn step(context: &mut Context, id: &str, name: &str, bytes: usize, image: bool) {
        context.messages.push(Message::Assistant(Reply {
            text: String::new(),
            calls: vec![cubebot_providers::FunctionCall {
                call_id: id.into(),
                name: name.into(),
                arguments: String::new(),
            }],
            native: serde_json::Value::Null,
            cut_off: false,
        }));
        context.messages.push(Message::ToolResult {
            call_id: id.into(),
            output: "y".repeat(bytes),
            image: image.then(|| "png".into()),
            loaded: Vec::new(),
        });
    }

    fn cleared(message: &Message) -> bool {
        matches!(message, Message::ToolResult { output, image: None, .. } if output == MASKED)
    }

    #[test]
    fn the_last_count_plus_estimated_growth_decides_when_to_summarize() {
        let mut context = Context::assemble(&turn(None), Vec::new(), 1000, Vec::new());
        assert!(!context.full());
        context.messages.push(Message::User("x".repeat(2400)));
        assert!(context.full(), "before any count, the estimate decides");
        let mut context = Context::assemble(&turn(None), Vec::new(), 1000, Vec::new());
        let said = Reply {
            text: String::new(),
            calls: Vec::new(),
            native: serde_json::Value::Null,
            cut_off: false,
        };
        context.measured(usage(700, 90), &said);
        context.messages.push(Message::Assistant(said.clone()));
        assert!(!context.full());
        context.measured(None, &said);
        step(&mut context, "c", "bash", 24, false);
        assert!(!context.full(), "799 of 1000");
        context.messages.push(Message::User("zzz".into()));
        assert!(
            context.full(),
            "a result appended after the count tips it to 80%"
        );
        assert_eq!(text(context.summarizing().last().unwrap()), SUMMARIZE);
    }

    #[test]
    fn a_failed_summary_waits_for_a_tenth_of_the_window_more_before_another() {
        let mut context = Context::assemble(&turn(None), Vec::new(), 1000, Vec::new());
        context.messages.push(Message::User("x".repeat(2400)));
        assert!(context.full());
        context.compaction_failed();
        assert!(!context.full());
        context.messages.push(Message::User("x".repeat(150)));
        assert!(!context.full());
        context.messages.push(Message::User("x".repeat(300)));
        assert!(context.full());
    }

    #[test]
    fn old_tool_output_is_cleared_in_one_large_step_keeping_recent_steps_and_skills() {
        let mut context = Context::assemble(&turn(None), Vec::new(), 1_000_000, Vec::new());
        step(&mut context, "skill", "load_skill", 30_000, false);
        step(&mut context, "shot", "computer", 30_000, true);
        for index in 2..12 {
            step(
                &mut context,
                &format!("c{index}"),
                "read_file",
                30_000,
                false,
            );
        }
        context.mask();
        assert!(
            !context.messages.iter().any(cleared),
            "two old steps free under 20k tokens, so nothing is cleared yet"
        );
        step(&mut context, "c12", "read_file", 30_000, false);
        context.mask();
        let results: Vec<&Message> = context
            .messages
            .iter()
            .filter(|message| matches!(message, Message::ToolResult { .. }))
            .collect();
        assert!(!cleared(results[0]), "a loaded skill stays whole");
        assert!(cleared(results[1]) && cleared(results[2]));
        assert!(!results[3..].iter().any(|message| cleared(message)));
        step(&mut context, "c13", "read_file", 30_000, false);
        context.mask();
        assert_eq!(context.messages.iter().filter(|m| cleared(m)).count(), 2);
    }

    #[test]
    fn large_inputs_of_old_calls_are_cleared_with_their_outputs() {
        let mut context = Context::assemble(&turn(None), Vec::new(), 1_000_000, Vec::new());
        let file = format!("cat > app.ts <<'EOF'\n{}\nEOF", "x".repeat(120_000));
        let input = serde_json::json!({ "command": file }).to_string();
        let natives = [
            serde_json::json!([{"type":"function_call","call_id":"c0","name":"bash","arguments":input}]),
            serde_json::json!([{"type":"tool_use","id":"c1","name":"bash","input":{"command":file}}]),
            serde_json::json!({"role":"assistant","tool_calls":[{"id":"c2","function":{"name":"bash","arguments":input}}]}),
        ];
        for (index, native) in natives.into_iter().enumerate() {
            let id = format!("c{index}");
            step(&mut context, &id, "bash", 100, false);
            let Some(Message::Assistant(reply)) = context.messages.iter_mut().rev().nth(1) else {
                unreachable!()
            };
            reply.calls[0].arguments.clone_from(&input);
            reply.native = native;
        }
        for index in 3..13 {
            step(&mut context, &format!("c{index}"), "bash", 100, false);
        }
        context.mask();
        let replies: Vec<&Reply> = context
            .messages
            .iter()
            .filter_map(|message| match message {
                Message::Assistant(reply) if !reply.calls.is_empty() => Some(reply),
                _ => None,
            })
            .collect();
        for reply in &replies[..3] {
            let call = &reply.calls[0];
            assert_eq!(call.name, "bash");
            assert!(call.arguments.len() < 400, "{}", call.arguments);
            assert!(
                call.arguments.contains("cat > app.ts"),
                "{}",
                call.arguments
            );
            assert!(reply.native.to_string().len() < 600, "{}", reply.native);
            assert!(
                reply.native.to_string().contains("cat > app.ts"),
                "{}",
                reply.native
            );
        }
        assert!(
            replies[1].native[0]["input"].is_object(),
            "Messages keeps an object"
        );
        assert!(replies[2].native["tool_calls"][0]["function"]["arguments"].is_string());
        assert!(
            context.messages.iter().filter(|m| cleared(m)).count() == 3,
            "the small outputs of those steps are cleared with them"
        );
    }

    #[test]
    fn a_small_context_keeps_every_tool_result() {
        let mut context = Context::assemble(&turn(None), Vec::new(), 1_000_000, Vec::new());
        for index in 0..30 {
            step(&mut context, &format!("c{index}"), "bash", 3_000, true);
        }
        context.mask();
        assert!(!context.messages.iter().any(cleared));
    }

    #[test]
    fn compaction_keeps_the_request_and_the_recent_steps_that_fit() {
        let mut present = turn(None);
        present.situation = Some("Present: Ana.".into());
        let mut context = Context::assemble(&present, Vec::new(), 1000, Vec::new());
        for id in ["c1", "c2", "c3"] {
            step(&mut context, id, "bash", 300, false);
        }
        context.messages.push(Message::User("go on".into()));
        context.compacted("the gist", &present, vec!["Workspace.".into()]);
        let texts: Vec<&str> = context.messages.iter().map(text).collect();
        assert!(texts[0].ends_with("the gist"));
        let output = "y".repeat(300);
        assert_eq!(
            texts[1..],
            [
                "now",
                "Present: Ana.",
                "Workspace.",
                "",
                &output,
                "",
                &output,
                "go on"
            ]
        );
        assert_eq!(context.request(&present, None).anchor, Some(1));
        let mut context = Context::assemble(&present, Vec::new(), 1000, Vec::new());
        step(&mut context, "big", "bash", 3_000, false);
        context.compacted("the gist", &present, Vec::new());
        assert_eq!(
            context.messages.len(),
            5,
            "the last step stays even when large"
        );
        let mut context = Context::assemble(&present, Vec::new(), 1000, Vec::new());
        context.compacted("the gist", &present, Vec::new());
        assert_eq!(context.messages.len(), 3);
    }

    #[test]
    fn what_changes_between_turns_follows_the_message_the_next_turn_repeats() {
        let mut now = turn(None);
        now.situation = Some("Present with you in the meeting: Ana.".into());
        now.attachments = vec![cubebot_protocol::runtime::TurnFile {
            file: uuid::Uuid::nil(),
            name: "plan.pdf".into(),
            content_type: None,
            size: 3,
        }];
        let context = Context::assemble(&now, Vec::new(), 1000, Vec::new());
        let anchor = context.request(&now, None).anchor.unwrap();
        assert_eq!(text(&context.messages[anchor]), "now");
        let texts: Vec<&str> = context.messages.iter().map(text).collect();
        assert!(texts[anchor + 1].contains("plan.pdf"));
        assert_eq!(texts[anchor + 2], "Present with you in the meeting: Ana.");
        assert!(!context.system.contains("Ana"));
        let mut next = turn(None);
        next.history.push(Exchange {
            message: now.message.clone(),
            response: "done".into(),
        });
        let later = Context::assemble(&next, Vec::new(), 1000, Vec::new());
        assert_eq!(
            text(&later.messages[anchor]),
            text(&context.messages[anchor])
        );
        assert_eq!(later.request(&next, None).anchor, Some(anchor + 2));
    }

    #[test]
    fn tools_held_for_later_are_named_whenever_find_tools_is_offered() {
        let tool = |name: &str, deferred: bool| Tool {
            name: name.into(),
            description: String::new(),
            parameters: serde_json::json!({}),
            strict: false,
            computer: false,
            deferred,
        };
        assert!(!system(&[tool("bash", false)], "x").contains(DEFERRED));
        assert!(system(&[tool(crate::connections::FIND, false)], "x").contains(DEFERRED));
    }
}
