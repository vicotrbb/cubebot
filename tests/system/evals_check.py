"""tests/evals' graders and the eval report's arithmetic; needs no Docker.

Every task's check must fail on its untouched workspace and pass after its reference
solution, so a grader that passes anything, or nothing, is caught before a paid run.
"""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

from evals import load, measured, summarize


def graded(task, solved):
    """Seeds the task in a temporary home, runs its solution if asked, then checks."""
    with tempfile.TemporaryDirectory() as directory:
        home = Path(directory, "home")
        workspace = task["path"] / "workspace"
        if workspace.is_dir():
            shutil.copytree(workspace, home)
        else:
            home.mkdir()
        env = os.environ | {
            "HOME": str(home),
            "EVAL_TASK": str(task["path"]),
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
    def test_every_task_has_a_prompt_and_a_check(self):
        tasks = load()
        self.assertTrue(tasks)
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


def record(task, passed, **values):
    base = {"task": task, "passed": passed, "cost_usd": 0.5, "unpriced": 0}
    return base | values


class ReportTest(unittest.TestCase):
    def test_summary(self):
        records = [
            record("a", True),
            record("a", False, cost_usd=1.0),
            record("b", True, unpriced=2),
            record("b", False),
        ]
        summary = summarize(records)
        self.assertEqual((summary["trials"], summary["passed"]), (4, 2))
        self.assertEqual(summary["success_rate"], 0.5)
        self.assertEqual(summary["cost_usd"], 2.5)
        self.assertEqual(summary["unpriced_calls"], 2)

    def test_cost_from_a_trace(self):
        trace = {
            "events": [
                {"payload": {"kind": "usage", "cost_usd": 0.01}},
                {"payload": {"kind": "tool_call", "id": "1", "name": "bash"}},
                {"payload": {"kind": "usage", "cost_usd": None}},
            ]
        }
        self.assertEqual(measured(trace), {"cost_usd": 0.01, "unpriced": 1})


if __name__ == "__main__":
    unittest.main()
