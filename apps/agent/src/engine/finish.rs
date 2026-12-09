//! How a turn that used tools may end: the completion check on changed code, then one finishing review.
use cubebot_providers::FunctionCall;
use serde_json::Value;
use std::path::Path;

pub(super) const REVIEWED: &str = "DONE";
const REVIEW: &str = "Before you finish, review your work against the request the way a demanding reviewer would. Is every part of what was asked actually done and done well, not only started, planned or described? Did you verify the result wherever you could? Did you offer next steps that are safe, reversible and clearly useful, such as a draft, a file, a knowledge base page, more research or a check, instead of doing them? If anything is missing, do it now with your tools, then write your complete final reply; it replaces your previous one, so it must stand on its own. Stop to ask only when the next step would send or publish something on the person's behalf, spend money, delete things, or needs a decision only they can make. If the work is complete, reply with exactly DONE and nothing else.";
/// Reviewers asked to find problems always find some, so a code review is held to correctness.
const REVIEW_CODE: &str = "Before you finish, review your change for correctness against the request, the way a demanding reviewer would. Read the request again and read your diff, with git diff when the project uses git. Does the change do everything that was asked, handle the inputs and edge cases the request implies, and leave everything else working? Did the check you ran exercise this change? Judge correctness only: do not add features, options, abstractions or tests the request does not need, and do not restyle code that works. If something is wrong, fix it, run the check again with verify set to true, then write your complete final reply; it replaces your previous one, so it must stand on its own. If the change is correct, reply with exactly DONE and nothing else.";
const UNVERIFIED: &str = "You changed code in this turn and no check has passed since your last change. Run the check that proves the change works, such as the project's tests, build, type checker or linter, with bash and verify set to true. Fix what fails and run it again. Then write your complete final reply; it replaces your previous one, so it must stand on its own.";
const LAST: &str = "If the check still cannot pass, say plainly in your final reply what failed and what you could not verify.";
const ITEMS: &str = "Your items in this task still show as todo or doing, so the people following it see the work as unfinished. Mark each one with task_item: done, skipped with why, or doing if it truly is not finished:";
/// Source files a build or test checks; anything else (notes, reports, HTML, JSON, YAML) ends a turn without one.
const CODE: [&str; 50] = [
    "rs", "go", "py", "pyi", "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx", "vue", "svelte",
    "java", "kt", "kts", "scala", "groovy", "swift", "m", "mm", "c", "h", "cc", "cpp", "cxx",
    "hpp", "cs", "fs", "rb", "php", "ex", "exs", "erl", "hs", "ml", "clj", "dart", "lua", "pl",
    "r", "jl", "zig", "nim", "sh", "bash", "zsh", "ps1", "sql",
];

/// Whether the turn's code changes have passed a check the agent marked as verifying them.
#[derive(Default)]
pub(super) struct Check {
    coded: bool,
    unverified: bool,
    pushbacks: u32,
    /// The reply the agent was sent back from, kept if the next one says nothing new.
    sent_back_from: String,
    /// Task items this turn marked done or skipped.
    closed: Vec<i64>,
}

impl Check {
    /// The agent is sent back this many times; then its reply stands.
    const MOST: u32 = 2;

    /// One response's calls, which run in parallel: a check among them may have run before an edit beside it landed.
    pub(super) fn ran(&mut self, calls: &[FunctionCall], succeeded: &[bool]) {
        let done = || calls.iter().zip(succeeded).filter(|(_, ok)| **ok);
        self.closed
            .extend(done().filter_map(|(call, _)| closes(call)));
        if done().any(|(call, _)| changes_code(call)) {
            self.coded = true;
            self.unverified = true;
            return;
        }
        let mut checks = calls
            .iter()
            .zip(succeeded)
            .filter(|(call, _)| verifies(call));
        if let Some((_, &first)) = checks.next() {
            let passed = first && checks.all(|(_, ok)| *ok);
            self.unverified = self.coded && !passed;
        }
    }

    /// What sends the agent back to verify, or nothing once its change passed or the reminders are spent.
    pub(super) fn pushback(&mut self, reply: &str) -> Option<String> {
        if !self.unverified || self.pushbacks >= Self::MOST {
            return None;
        }
        self.pushbacks += 1;
        self.keep(reply);
        Some(if self.pushbacks == Self::MOST {
            format!("{UNVERIFIED} {LAST}")
        } else {
            UNVERIFIED.into()
        })
    }

    /// Keeps a reply the agent is sent back from, so a later empty or DONE reply leaves it standing.
    pub(super) fn keep(&mut self, reply: &str) {
        if !reply.trim().is_empty() {
            reply.clone_into(&mut self.sent_back_from);
        }
    }

    /// A reply after a reminder that is empty or only DONE leaves the earlier answer standing.
    pub(super) fn standing(&mut self, reply: String) -> String {
        let said = reply.trim().trim_end_matches('.');
        if !self.sent_back_from.is_empty() && (said.is_empty() || said == REVIEWED) {
            return std::mem::take(&mut self.sent_back_from);
        }
        reply
    }

    /// The finishing review, naming the task items still open after this turn's own updates.
    pub(super) fn review(&self, open_items: &[String]) -> String {
        let review = if self.coded { REVIEW_CODE } else { REVIEW };
        let open: Vec<&str> = open_items
            .iter()
            .filter(|item| {
                let number = item.trim_start_matches('#').split(' ').next();
                !self
                    .closed
                    .iter()
                    .any(|closed| Some(closed.to_string().as_str()) == number)
            })
            .map(String::as_str)
            .collect();
        if open.is_empty() {
            return review.into();
        }
        format!("{review}\n\n{ITEMS} {}.", open.join("; "))
    }
}

/// A file tool writing a code file, or a bash command redirecting into one, since agents write
/// code with heredocs despite being told not to.
pub(super) fn changes_code(call: &FunctionCall) -> bool {
    let input: Value = serde_json::from_str(&call.arguments).unwrap_or_default();
    match call.name.as_str() {
        "write_file" | "edit_file" => code_file(input["path"].as_str().unwrap_or_default()),
        "bash" => {
            let command = input["command"].as_str().unwrap_or_default();
            written(command)
                .into_iter()
                .chain(python_written(command))
                .any(code_file)
        }
        _ => false,
    }
}

fn code_file(path: &str) -> bool {
    let path = Path::new(path);
    !scratch(path)
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| CODE.iter().any(|code| extension.eq_ignore_ascii_case(code)))
}

/// The files a command writes with `>`, `>>` or `tee`, a heredoc into a file included.
/// shortcut: a word matcher, not a shell parser, so a quoted `> x.py` counts too; parse the shell if that misfires.
fn written(command: &str) -> Vec<&str> {
    let mut paths = Vec::new();
    let mut rest = command;
    while let Some(at) = rest.find('>') {
        rest = rest[at + 1..].trim_start_matches(['>', '|']).trim_start();
        // `2>&1` and `>&2` point at a descriptor, not a file.
        if !rest.starts_with('&') {
            paths.push(word(rest));
        }
    }
    let mut words = command.split_whitespace();
    while words.by_ref().any(|tee| tee == "tee") {
        for argument in words.by_ref().filter(|argument| !argument.starts_with('-')) {
            let path = word(argument);
            if path.is_empty() {
                break;
            }
            paths.push(path);
            if path.len() < argument.trim_end_matches(['\'', '"']).len() {
                break;
            }
        }
    }
    paths
}

/// The files a python heredoc or -c string writes with `open('<path>', 'w'|'a')` or
/// `Path('<path>').write_text(`.
/// shortcut: a word matcher on literal paths only; a path held in a variable is missed.
fn python_written(command: &str) -> Vec<&str> {
    if !command
        .split_whitespace()
        .any(|word| matches!(word, "python" | "python3"))
    {
        return Vec::new();
    }
    let opened = command.match_indices("open(").filter_map(|(at, _)| {
        let (path, rest) = quoted(&command[at + 5..])?;
        let mode = rest.trim_start().strip_prefix(',')?.trim_start();
        let mode = mode.strip_prefix("mode=").unwrap_or(mode);
        quoted(mode)
            .is_some_and(|(mode, _)| mode.starts_with(['w', 'a']))
            .then_some(path)
    });
    let texts = command.match_indices("Path(").filter_map(|(at, _)| {
        let (path, rest) = quoted(&command[at + 5..])?;
        rest.starts_with(").write_text(").then_some(path)
    });
    opened.chain(texts).collect()
}

/// A string literal at the start of the text, and the text after it.
fn quoted(text: &str) -> Option<(&str, &str)> {
    let quote = text.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let (inside, rest) = text[1..].split_once(quote)?;
    Some((inside, rest))
}

/// The path at the start of the text, up to a space or a shell operator, without its quotes.
fn word(text: &str) -> &str {
    let end = text
        .find(|c: char| c.is_whitespace() || ";|&()<>".contains(c))
        .unwrap_or(text.len());
    text[..end].trim_matches(['\'', '"'])
}

/// Throwaway helpers in ~/scratch, such as a screenshot script, are not the change a check proves.
fn scratch(path: &Path) -> bool {
    let workspace = std::env::var_os("CUBEBOT_WORKSPACE_DIRECTORY").unwrap_or_default();
    let inside = path
        .strip_prefix("~")
        .or_else(|_| path.strip_prefix(&workspace))
        .unwrap_or(path);
    inside.is_relative() && inside.starts_with("scratch")
}

/// The item a successful task_item call marked done or skipped.
fn closes(call: &FunctionCall) -> Option<i64> {
    let input: Value = serde_json::from_str(&call.arguments).ok()?;
    (call.name == "task_item" && matches!(input["status"].as_str(), Some("done" | "skipped")))
        .then(|| input["item"].as_i64())?
}

fn verifies(call: &FunctionCall) -> bool {
    call.name == "bash"
        && serde_json::from_str::<Value>(&call.arguments).is_ok_and(|input| input["verify"] == true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, arguments: Value) -> FunctionCall {
        FunctionCall {
            call_id: "call".into(),
            name: name.into(),
            arguments: arguments.to_string(),
        }
    }
    fn edit(path: &str) -> FunctionCall {
        call("edit_file", serde_json::json!({ "path": path }))
    }
    fn bash(verify: bool) -> FunctionCall {
        call(
            "bash",
            serde_json::json!({ "command": "cargo test", "verify": verify }),
        )
    }

    #[test]
    fn a_code_change_sends_the_agent_back_twice_until_a_marked_check_passes() {
        let mut check = Check::default();
        assert!(check.pushback("Done.").is_none());
        assert_eq!(check.review(&[]), REVIEW);
        check.ran(&[edit("src/lib.rs")], &[true]);
        assert_eq!(check.review(&[]), REVIEW_CODE);
        check.ran(&[bash(false)], &[true]);
        assert_eq!(check.pushback("Done.").as_deref(), Some(UNVERIFIED));
        check.ran(&[bash(true)], &[false]);
        let last = check.pushback("Done.").unwrap();
        assert!(last.ends_with(LAST), "{last}");
        assert!(
            check.pushback("Done.").is_none(),
            "the reply stands after two"
        );
    }

    #[test]
    fn an_empty_or_done_reply_after_a_reminder_keeps_the_earlier_answer() {
        let mut check = Check::default();
        assert_eq!(
            check.standing("DONE".into()),
            "DONE",
            "only after a reminder"
        );
        check.ran(&[edit("src/lib.rs")], &[true]);
        assert!(check.pushback("Added the parser.").is_some());
        assert_eq!(check.standing("Done.".into()), "Done.");
        assert_eq!(check.standing("DONE".into()), "Added the parser.");
        assert_eq!(
            check.standing("Verified: tests pass.".into()),
            "Verified: tests pass."
        );
    }

    #[test]
    fn a_passing_check_clears_it_until_the_next_change() {
        let mut check = Check::default();
        check.ran(
            &[call("write_file", serde_json::json!({"path": "app.py"}))],
            &[true],
        );
        check.ran(&[bash(true)], &[true]);
        assert!(check.pushback("Done.").is_none());
        check.ran(&[edit("app.py")], &[true]);
        assert!(check.pushback("Done.").is_some());
        check.ran(&[bash(true), bash(true)], &[true, false]);
        assert!(
            check.pushback("Done.").is_some(),
            "every check in a response must pass"
        );
    }

    #[test]
    fn a_check_beside_an_edit_does_not_verify_it() {
        let mut check = Check::default();
        check.ran(&[edit("main.go"), bash(true)], &[true, true]);
        assert!(check.pushback("Done.").is_some());
    }

    #[test]
    fn prose_failed_edits_and_unchanged_turns_need_no_check() {
        let mut check = Check::default();
        check.ran(
            &[
                edit("notes/REPORT.MD"),
                edit("data.csv"),
                edit("report.html"),
                edit("data.json"),
                edit("config.yaml"),
                edit("NOTES"),
            ],
            &[true, true, true, true, true, true],
        );
        check.ran(&[edit("src/lib.rs")], &[false]);
        check.ran(&[bash(true)], &[false]);
        assert!(check.pushback("Done.").is_none());
        assert_eq!(check.review(&[]), REVIEW);
    }

    #[test]
    fn the_review_names_the_task_items_still_open() {
        let mut check = Check::default();
        let open = [
            "#1 Draft the API".to_owned(),
            "#2 Test it".to_owned(),
            "#12 Ship".to_owned(),
        ];
        check.ran(
            &[
                call(
                    "task_item",
                    serde_json::json!({"item": 1, "status": "done", "note": null}),
                ),
                call(
                    "task_item",
                    serde_json::json!({"item": 2, "status": "doing", "note": null}),
                ),
            ],
            &[true, true],
        );
        let review = check.review(&open);
        assert!(review.starts_with(REVIEW), "{review}");
        assert!(
            review.ends_with(&format!("{ITEMS} #2 Test it; #12 Ship.")),
            "{review}"
        );
        check.ran(
            &[
                call(
                    "task_item",
                    serde_json::json!({"item": 2, "status": "skipped", "note": "no"}),
                ),
                call(
                    "task_item",
                    serde_json::json!({"item": 12, "status": "done", "note": null}),
                ),
            ],
            &[true, false],
        );
        assert!(check.review(&open).ends_with(&format!("{ITEMS} #12 Ship.")));
        assert_eq!(
            check.review(&[]),
            REVIEW,
            "outside a task the review is unchanged"
        );
    }

    #[test]
    fn a_bash_command_writing_a_code_file_is_a_code_change() {
        let run = |command: &str| call("bash", serde_json::json!({ "command": command }));
        for command in [
            "cat > src/app.ts <<'EOF'\nexport const a = 1 > 0;\nEOF",
            "cat <<EOF >> \"lib/util.py\"\nx = 1\nEOF",
            "printf 'x' >main.go",
            "cat <<'EOF' | tee -a server.rs > /dev/null\nfn main() {}\nEOF",
            "echo hi | tee notes.md app.js",
            "cd proj && cat > ~/projects/site/index.tsx <<'EOF'\n<div>hi</div>\nEOF",
            "python3 - <<'EOF'\nwith open('src/app.py', 'w') as f:\n    f.write(code)\nEOF",
            "python -c \"open('lib/util.ts', mode='a').write('x')\"",
            "python3 <<'EOF'\nfrom pathlib import Path\nPath(\"web/main.js\").write_text(js)\nEOF",
        ] {
            assert!(changes_code(&run(command)), "{command}");
        }
        for command in [
            "cargo test 2>&1 | tail -25",
            "cat > notes.md <<'EOF'\nconst a = b => c;\nEOF",
            "npm test > log.txt 2>&1; echo $? >> log.txt",
            "cat > ~/scratch/probe.py <<'EOF'\nprint(1)\nEOF",
            "tee -a out.log < input.ts",
            "grep -n 'fn main' src/main.rs",
            "python3 - <<'EOF'\nprint(open('src/app.py').read())\nEOF",
            "python3 - <<'EOF'\nopen('notes.md', 'w').write(text)\nEOF",
            "python3 -c \"open('scratch/probe.py', 'w').write('1')\"",
            "node -e \"open('src/app.py', 'w')\"",
            "python3 - <<'EOF'\nprint(Path('src/app.py').read_text())\nEOF",
        ] {
            assert!(!changes_code(&run(command)), "{command}");
        }
        let mut check = Check::default();
        check.ran(&[run("cat > src/lib.rs <<'EOF'\nfn a() {}\nEOF")], &[true]);
        assert_eq!(check.review(&[]), REVIEW_CODE);
        assert!(check.pushback("Done.").is_some());
    }

    #[test]
    fn scratch_helpers_are_not_a_code_change() {
        for path in ["scratch/shots/capture.js", "~/scratch/probe.py"] {
            assert!(!changes_code(&edit(path)), "{path}");
        }
        for path in [
            "projects/app/scratch.py",
            "scratchpad/app.py",
            "/tmp/scratch/a.py",
        ] {
            assert!(changes_code(&edit(path)), "{path}");
        }
    }
}
