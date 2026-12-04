"""tests/evals' graders and the eval report's arithmetic; needs no Docker.

Every task's check must fail on its untouched workspace and pass after its reference
solution, so a grader that passes anything, or nothing, is caught before a paid run.
"""

import http.server
import json
import os
import shutil
import subprocess
import tempfile
import threading
import unittest
import urllib.error
import urllib.request
from pathlib import Path

from evals import SLICES, StandIn, load, measured, summarize

# What the runner gives a check when the agent left nothing in the console.
EMPTY = {"kb": [], "apps": [], "routines": [], "requests": [], "response": ""}


def graded(task, solved):
    """Seeds the task in a temporary home, runs its solution if asked, then checks."""
    with tempfile.TemporaryDirectory() as directory:
        home, state = Path(directory, "home"), Path(directory, "state")
        workspace = task["path"] / "workspace"
        if workspace.is_dir():
            shutil.copytree(workspace, home)
        else:
            home.mkdir()
        state.mkdir()
        for key, value in EMPTY.items():
            (state / f"{key}.json").write_text(json.dumps(value))
        env = os.environ | {
            "HOME": str(home),
            "EVAL_TASK": str(task["path"]),
            "EVAL_STATE": str(state),
            "PYTHONDONTWRITEBYTECODE": "1",
        }

        def bash(script):
            return subprocess.run(
                ["bash", "-c", script],
                cwd=home,
                env=env,
                capture_output=True,
                text=True,
                timeout=120,
            )

        if setup := task.get("setup"):
            ready = bash(setup)
            assert ready.returncode == 0, ready.stderr
        if solved:
            done = bash(f"bash {task['path'] / 'solution.sh'}")
            assert done.returncode == 0, done.stderr
        return bash(f"bash {task['path'] / 'check.sh'}")


class TasksTest(unittest.TestCase):
    def test_the_suite_has_twenty_to_fifty_tasks_in_every_slice(self):
        tasks = load()
        self.assertTrue(20 <= len(tasks) <= 50, len(tasks))
        self.assertEqual({task["slice"] for task in tasks}, set(SLICES))
        for task in tasks:
            self.assertTrue(task["prompt"].strip(), task["name"])
            self.assertTrue((task["path"] / "check.sh").is_file(), task["name"])

    def test_each_check_fails_untouched_and_passes_its_reference_solution(self):
        for task in load():
            with self.subTest(task=task["name"]):
                untouched = graded(task, solved=False)
                self.assertNotEqual(untouched.returncode, 0, untouched.stdout)
                solved = graded(task, solved=True)
                self.assertEqual(solved.returncode, 0, solved.stdout + solved.stderr)


def record(task, passed, status="complete", **values):
    base = {
        "task": task,
        "slice": "coding",
        "passed": passed,
        "status": status,
        "seconds": 60.0,
        "cost_usd": 0.5,
        "unpriced": 0,
        "input_tokens": 1000,
        "cached_tokens": 800,
        "edits": 2,
        "failed_edits": 0,
    }
    return base | values


class ReportTest(unittest.TestCase):
    def test_summary(self):
        records = [
            record("a", True),
            record("a", True),
            record("b", True),
            # Said done, and the check failed: a false completion.
            record("b", False, failed_edits=1),
            # Never said done: a failure but not a false completion.
            record("c", False, status="timeout", cost_usd=1.0),
            record("c", False, status="failed"),
        ]
        summary = summarize(records)
        self.assertEqual(summary["passed"], 3)
        self.assertEqual(summary["success_rate"], 0.5)
        self.assertEqual(summary["false_completion_rate"], 0.25)
        self.assertEqual(summary["pass_at_k"], round(2 / 3, 4))
        self.assertEqual(summary["pass_all_k"], round(1 / 3, 4))
        self.assertEqual(summary["cost_per_success"], round(3.5 / 3, 4))
        self.assertEqual(summary["seconds_per_success"], 120.0)
        self.assertEqual(summary["edit_failure_rate"], round(1 / 12, 4))
        self.assertEqual(summary["cache_hit_rate"], 0.8)

    def test_nothing_passed(self):
        summary = summarize([record("a", False)])
        self.assertIsNone(summary["cost_per_success"])
        self.assertEqual(summary["false_completion_rate"], 1.0)

    def test_measured_from_a_trace(self):
        def event(**payload):
            return {"payload": payload}

        trace = {
            "events": [
                event(
                    kind="usage",
                    input_tokens=100,
                    output_tokens=10,
                    cached_input_tokens=60,
                    cost_usd=0.01,
                    stage="reply",
                ),
                event(kind="tool_call", id="1", name="edit_file", input={}),
                event(
                    kind="tool_result",
                    id="1",
                    outcome={"status": "exited", "code": None, "output": "bad"},
                ),
                event(kind="tool_call", id="2", name="write_file", input={}),
                event(
                    kind="tool_result",
                    id="2",
                    outcome={"status": "exited", "code": 0, "output": ""},
                ),
                event(kind="tool_call", id="3", name="bash", input={}),
                event(
                    kind="tool_result",
                    id="3",
                    outcome={"status": "exited", "code": 1, "output": ""},
                ),
                event(kind="review", outcome="unverified"),
                event(
                    kind="usage",
                    input_tokens=200,
                    output_tokens=20,
                    cached_input_tokens=0,
                    cost_usd=None,
                    stage="review",
                ),
            ]
        }
        got = measured(trace)
        self.assertEqual(got["model_calls"], 2)
        self.assertEqual(got["cost_usd"], 0.01)
        self.assertEqual(got["unpriced"], 1)
        self.assertEqual((got["input_tokens"], got["cached_tokens"]), (300, 60))
        self.assertEqual(
            (got["tool_calls"], got["edits"], got["failed_edits"]), (3, 2, 1)
        )
        self.assertEqual(got["reviews"], ["unverified"])


class StandInTest(unittest.TestCase):
    def test_serves_only_the_task_api_and_records_writes(self):
        StandIn.api = load()[0]["path"].parent / "inbox-triage/api"
        StandIn.received = []
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), StandIn)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        origin = f"http://127.0.0.1:{server.server_port}"

        def call(path, method="GET", body=None):
            request = urllib.request.Request(origin + path, body, method=method)
            try:
                with urllib.request.urlopen(request, timeout=5) as response:
                    return response.status, json.loads(response.read())
            except urllib.error.HTTPError as error:
                error.close()
                return error.code, None

        try:
            self.assertEqual(call("/")[0], 200)
            status, body = call("/messages/m4")
            self.assertEqual((status, body["subject"]), (200, "Saturday"))
            self.assertEqual(call("/../task")[0], 404)
            self.assertEqual(call("/messages/%2e%2e/%2e%2e/task")[0], 404)
            self.assertEqual(call("/messages/forward", "POST", b'{"to":"x"}')[0], 200)
            self.assertEqual(
                StandIn.received,
                [{"method": "POST", "path": "/messages/forward", "body": '{"to":"x"}'}],
            )
        finally:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    unittest.main()
