"""Agent evals: tests/evals' real tasks on a real model, graded on the end state.

Each trial is a new agent, so a clean `container` sandbox: the task's workspace is
copied in, its request is sent once, and when the turn ends its hidden check runs in
that sandbox against the files the agent left. The report gives success rate and cost.

Needs Docker, OpenSSL, CUBEBOT_EVAL_PROVIDER (openai, anthropic, ...),
CUBEBOT_EVAL_MODEL and CUBEBOT_EVAL_KEY_FILE; OpenAI also needs
CUBEBOT_EVAL_CONTEXT_WINDOW. Optional: CUBEBOT_EVAL_TRIALS (default 3),
CUBEBOT_EVAL_TASKS (comma-separated names) and CUBEBOT_EVAL_DIRECTORY (default
target/evals/<time>). It spends real money; the report says how much.
"""

import io
import json
import os
import secrets
import socket
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
import uuid
from datetime import UTC, datetime
from pathlib import Path

from cluster_chat_setup import wait_for
from docker_desktop import container
from docker_sandbox import (
    ROOT,
    Api,
    agent,
    bridge,
    build,
    command,
    configure,
    live,
    remove,
    sign_in,
)
from integration import run_database
from smoke import running

TASKS = ROOT / "tests/evals"
WORKSPACE = "/var/lib/cubebot/workspace"
TOOL_USER = "10001:10001"
ENDED = ("complete", "failed", "cancelled")
INSTRUCTIONS = (
    "You are Eval, an assistant who works for one person on whatever they ask: "
    "code, documents, data and research."
)


def load(root=TASKS):
    """Every task: its directory name, task.toml and paths."""
    found = []
    for path in sorted(root.iterdir()):
        if (path / "task.toml").is_file():
            task = tomllib.loads((path / "task.toml").read_text())
            found.append(task | {"name": path.name, "path": path})
    return found


def archive(directory):
    """A tar of a directory's contents, for `tar -x` inside the sandbox."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w") as tar:
        for path in sorted(directory.iterdir()):
            tar.add(path, arcname=path.name)
    return buffer.getvalue()


def sandbox(name, script, stdin=b"", env=(), timeout=600):
    """Runs bash as the tool user in the agent's workspace."""
    flags = [f"--env={value}" for value in env]
    return subprocess.run(
        ["docker", "exec", "-i", "--user", TOOL_USER, "--workdir", WORKSPACE]
        + flags
        + [name, "bash", "-c", script],
        input=stdin,
        capture_output=True,
        timeout=timeout,
    )


def seed(name, task):
    workspace = task["path"] / "workspace"
    if workspace.is_dir():
        copied = sandbox(name, "tar -x", archive(workspace))
        assert copied.returncode == 0, copied.stderr
    if setup := task.get("setup"):
        done = sandbox(name, setup)
        assert done.returncode == 0, (task["name"], done.stdout, done.stderr)


def grade(name, task):
    """The task's check.sh against the end state; the agent never saw it."""
    steps = (
        ("rm -rf /tmp/eval && mkdir -p /tmp/eval/task", b""),
        ("tar -x -C /tmp/eval/task", archive(task["path"])),
    )
    for script, data in steps:
        loaded = sandbox(name, script, data)
        assert loaded.returncode == 0, loaded.stderr
    env = ("EVAL_TASK=/tmp/eval/task",)
    try:
        checked = sandbox(name, "bash /tmp/eval/task/check.sh", env=env, timeout=300)
    except subprocess.TimeoutExpired:
        return False, "check timed out"
    output = (checked.stdout + checked.stderr).decode(errors="replace")
    return checked.returncode == 0, output[-2000:]


def ended(api, identity, turn):
    rows = api(f"/api/conversations/{identity}/messages")
    row = next((row for row in rows if row["id"] == turn), None)
    return row if row and row["status"] in ENDED else None


def converse(api, identity, prompt, minutes):
    """Sends the request and waits for its turn; one past its time is cancelled."""
    path = f"/api/conversations/{identity}/messages"
    turn = api(path, command(message=prompt), expected=202)["id"]
    try:
        wait_for("the task's turn", lambda: ended(api, identity, turn), minutes * 60)
        return turn, False
    except RuntimeError:
        api(f"{path}/{turn}/cancel", method="POST", expected=204)
        wait_for("the cancelled turn", lambda: ended(api, identity, turn), 120)
        return turn, True


def measured(trace):
    """What one trial cost, from its trace."""
    usage = [e["payload"] for e in trace["events"] if e["payload"]["kind"] == "usage"]
    return {
        "cost_usd": sum(u.get("cost_usd") or 0 for u in usage),
        "unpriced": sum(u.get("cost_usd") is None for u in usage),
    }


def seconds(trace):
    start = datetime.fromisoformat(trace["created_at"])
    end = trace["completed_at"]
    return (datetime.fromisoformat(end) - start).total_seconds() if end else None


def trial(api, task, number):
    """One clean agent does one task once; returns its record and trace."""
    identity = agent(api, f"Eval {task['name']} {number}", INSTRUCTIONS)
    try:
        status = f"/api/agents/{identity}/status"
        wait_for("the agent's sandbox", lambda: api(status)["runtime_available"], 300)
        name = container(identity)
        seed(name, task)
        started = time.monotonic()
        turn, timed_out = converse(
            api, identity, task["prompt"], task.get("minutes", 20)
        )
        elapsed = time.monotonic() - started
        trace = api(f"/api/conversations/{identity}/messages/{turn}/trace")
        passed, check = grade(name, task)
    finally:
        retire(api, identity)
    record = {
        "task": task["name"],
        "trial": number,
        "status": "timeout" if timed_out else trace["status"],
        "passed": passed,
        "seconds": seconds(trace) or elapsed,
        "check": check,
        "response": reply(trace)[-2000:],
    } | measured(trace)
    return record, trace


def reply(trace):
    """The turn's final answer; empty when it never finished."""
    done = [e["payload"] for e in trace["events"] if e["payload"]["kind"] == "done"]
    return done[-1]["response"] if done else ""


def retire(api, identity):
    current = api(f"/api/agents/{identity}/status")
    body = command(expected_revision=current["revision"], action="retire")
    api(f"/api/agents/{identity}/lifecycle", body, expected=202)
    remove(identity)


def ratio(part, whole):
    return round(part / whole, 4) if whole else None


def summarize(records):
    """Headline numbers for a set of trials."""
    passed = sum(r["passed"] for r in records)
    return {
        "trials": len(records),
        "passed": passed,
        "success_rate": ratio(passed, len(records)),
        "cost_usd": round(sum(r["cost_usd"] for r in records), 4),
        "unpriced_calls": sum(r["unpriced"] for r in records),
    }


def report(records, model):
    """The run's summary as Markdown, then each task."""
    summary = summarize(records)
    lines = [f"# Eval run: {model}", ""]
    lines += [f"- {key}: {value}" for key, value in summary.items()]
    lines += ["", "| task | passed | statuses |", "| --- | --- | --- |"]
    for task in sorted({r["task"] for r in records}):
        mine = [r for r in records if r["task"] == task]
        statuses = ", ".join(r["status"] for r in mine)
        lines.append(
            f"| {task} | {sum(r['passed'] for r in mine)}/{len(mine)} | {statuses} |"
        )
    return "\n".join(lines) + "\n", summary


def settings():
    """The provider, model and run options from the environment."""
    missing = [
        name
        for name in (
            "CUBEBOT_EVAL_PROVIDER",
            "CUBEBOT_EVAL_MODEL",
            "CUBEBOT_EVAL_KEY_FILE",
        )
        if not os.environ.get(name)
    ]
    if missing:
        raise SystemExit(f"evals: set {', '.join(missing)}")
    provider = command(
        expected_revision=0,
        provider=os.environ["CUBEBOT_EVAL_PROVIDER"],
        model=os.environ["CUBEBOT_EVAL_MODEL"],
        api_key=Path(os.environ["CUBEBOT_EVAL_KEY_FILE"]).read_text().strip(),
    )
    if window := os.environ.get("CUBEBOT_EVAL_CONTEXT_WINDOW"):
        provider["context_window"] = int(window)
    wanted = {n for n in os.environ.get("CUBEBOT_EVAL_TASKS", "").split(",") if n}
    tasks = [t for t in load() if not wanted or t["name"] in wanted]
    if unknown := wanted - {t["name"] for t in tasks}:
        raise SystemExit(f"evals: no such tasks: {', '.join(sorted(unknown))}")
    stamp = datetime.now(UTC).strftime("%Y%m%dT%H%M%SZ")
    output = Path(
        os.environ.get("CUBEBOT_EVAL_DIRECTORY") or ROOT / "target/evals" / stamp
    )
    trials = int(os.environ.get("CUBEBOT_EVAL_TRIALS", "3"))
    return provider, tasks, trials, output


def run(directory, provider, tasks, trials, output):
    with socket.socket() as probe:
        probe.bind((bridge(), 0))
        address = f"{bridge()}:{probe.getsockname()[1]}"
    environment = configure(directory, address, "container")
    api = Api(f"https://{address}", directory / "ca/ca.crt")
    (output / "traces").mkdir(parents=True, exist_ok=True)
    records = []

    def workflow(_postgres, env):
        environment["CUBEBOT_DATABASE_URL"] = env["CUBEBOT_TEST_DATABASE_URL"]
        binary = [str(ROOT / "target/debug/cubebot-orchestrator")]
        with running(binary, ROOT, environment):
            wait_for("orchestrator HTTPS", lambda: live(api), timeout=30)
            database = env["CUBEBOT_TEST_DATABASE_URL"]
            sign_in(api, database, "eval-admin", secrets.token_urlsafe(24))
            api("/api/provider", provider)
            # Trial-major order spreads a provider's slow hour across every task.
            for number in range(1, trials + 1):
                for task in tasks:
                    record, trace = trial(api, task, number)
                    records.append(record)
                    with (output / "trials.jsonl").open("a") as file:
                        file.write(json.dumps(record) + "\n")
                    traced = output / "traces" / f"{task['name']}-{number}.json"
                    traced.write_text(json.dumps(trace, indent=1))
                    verdict = "PASS" if record["passed"] else "FAIL"
                    print(
                        f"{verdict} {task['name']} #{number} {record['status']} "
                        f"${record['cost_usd']:.4f} {record['seconds']:.0f}s"
                    )

    with tempfile.TemporaryDirectory(
        prefix="cubebot-postgres-", dir=ROOT / "target"
    ) as data:
        password = secrets.token_hex(24)
        name = f"cubebot-test-{uuid.uuid4().hex}"
        env = os.environ | {"POSTGRES_PASSWORD": password}
        run_database(name, env, password, os.path.abspath(data), workflow)
    return records


def main():
    provider, tasks, trials, output = settings()
    build("container")
    with tempfile.TemporaryDirectory() as directory:
        records = run(Path(directory), provider, tasks, trials, output)
    text, rows = report(records, f"{provider['provider']} {provider['model']}")
    (output / "report.md").write_text(text)
    (output / "summary.json").write_text(json.dumps(rows, indent=1))
    print(text)
    print(f"Trials, traces and report: {output}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
