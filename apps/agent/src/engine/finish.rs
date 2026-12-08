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
}

impl Check {
    /// The agent is sent back this many times; then its reply stands.
    const MOST: u32 = 2;

    /// One response's calls, which run in parallel: a check among them may have run before an edit beside it landed.
    pub(super) fn ran(&mut self, calls: &[FunctionCall], succeeded: &[bool]) {
        let done = || calls.iter().zip(succeeded).filter(|(_, ok)| **ok);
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
        if !reply.trim().is_empty() {
            reply.clone_into(&mut self.sent_back_from);
        }
        Some(if self.pushbacks == Self::MOST {
            format!("{UNVERIFIED} {LAST}")
        } else {
            UNVERIFIED.into()
        })
    }

    /// A reply after a reminder that is empty or only DONE leaves the earlier answer standing.
    pub(super) fn standing(&mut self, reply: String) -> String {
        let said = reply.trim().trim_end_matches('.');
        if !self.sent_back_from.is_empty() && (said.is_empty() || said == REVIEWED) {
            return std::mem::take(&mut self.sent_back_from);
        }
        reply
    }

    pub(super) fn review(&self) -> &'static str {
        if self.coded { REVIEW_CODE } else { REVIEW }
    }
}

pub(super) fn changes_code(call: &FunctionCall) -> bool {
    if !matches!(call.name.as_str(), "write_file" | "edit_file") {
        return false;
    }
    let input: Value = serde_json::from_str(&call.arguments).unwrap_or_default();
    let path = Path::new(input["path"].as_str().unwrap_or_default());
    !scratch(path)
        && path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| CODE.iter().any(|code| extension.eq_ignore_ascii_case(code)))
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
        assert_eq!(check.review(), REVIEW);
        check.ran(&[edit("src/lib.rs")], &[true]);
        assert_eq!(check.review(), REVIEW_CODE);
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
        assert_eq!(check.review(), REVIEW);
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
