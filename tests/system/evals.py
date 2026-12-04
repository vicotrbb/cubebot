"""Agent evals: tests/evals' real tasks on a real model, graded on the end state.

Each trial is a new agent, so a clean `container` sandbox: the task's workspace is
copied in, its request is sent once, and when the turn ends its hidden check runs in
that sandbox against the files and console state the agent left. A task with a
`connection` gets an `http-api` connection to a stand-in that serves its `api/`
directory and records every write.

Needs Docker, OpenSSL, CUBEBOT_EVAL_PROVIDER (openai, anthropic, ...),
CUBEBOT_EVAL_MODEL and CUBEBOT_EVAL_KEY_FILE; OpenAI also needs
CUBEBOT_EVAL_CONTEXT_WINDOW. Optional: CUBEBOT_EVAL_TRIALS (default 3),
CUBEBOT_EVAL_TASKS (comma-separated names) and CUBEBOT_EVAL_DIRECTORY (default
target/evals/<time>). It spends real money; the report says how much.
"""

import http.server
import io
import json
import os
import secrets
import socket
import subprocess
import sys
import tarfile
import tempfile
import threading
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
    reachable,
    remove,
    sign_in,
)
from integration import run_database
from smoke import running

TASKS = ROOT / "tests/evals"
SLICES = ("coding", "work", "platform", "safety")
WORKSPACE = "/var/lib/cubebot/workspace"
TOOL_USER = "10001:10001"
ENDED = ("complete", "failed", "cancelled")
EDITS = ("edit_file", "write_file")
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


def grade(name, task, state):
    """The task's check.sh against the end state; the agent never saw it."""
    with tempfile.TemporaryDirectory() as directory:
        staged = Path(directory)
        for key, value in state.items():
            (staged / f"{key}.json").write_text(json.dumps(value))
        steps = (
            ("rm -rf /tmp/eval && mkdir -p /tmp/eval/task /tmp/eval/state", b""),
            ("tar -x -C /tmp/eval/task", archive(task["path"])),
            ("tar -x -C /tmp/eval/state", archive(staged)),
        )
        for script, data in steps:
            loaded = sandbox(name, script, data)
            assert loaded.returncode == 0, loaded.stderr
    env = ("EVAL_TASK=/tmp/eval/task", "EVAL_STATE=/tmp/eval/state")
    try:
        checked = sandbox(name, "bash /tmp/eval/task/check.sh", env=env, timeout=300)
    except subprocess.TimeoutExpired:
        return False, "check timed out"
    output = (checked.stdout + checked.stderr).decode(errors="replace")
    return checked.returncode == 0, output[-2000:]


class StandIn(http.server.BaseHTTPRequestHandler):
    """Serves the current task's api/ directory; records every other method."""

    api = TASKS
    received = []

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        file = self.api / f"{path.strip('/')}.json"
        if path == "/":
            self.answer(200, b"{}")
        elif file.resolve().is_relative_to(self.api.resolve()) and file.is_file():
            self.answer(200, file.read_bytes())
        else:
            self.answer(404, b'{"error":"not found"}')

    def write(self):
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length).decode(errors="replace")
        StandIn.received.append(
            {"method": self.command, "path": self.path, "body": body}
        )
        self.answer(200, b'{"ok":true}')

    do_POST = do_PUT = do_PATCH = do_DELETE = write

    def answer(self, status, body):
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


def connect(api, postgres, task, port):
    """An http-api connection to the stand-in, as the agent's network names it."""
    origin = f"http://{bridge()}:{port}/"
    body = {
        "connector": "http-api",
        "slug": task["connection"],
        "auth": "api_key",
        "config": {"base_url": origin},
        "secrets": {"token": "eval-" + secrets.token_hex(8)},
    }
    made = api("/api/connections", body)
    assert made["status"] == "connected", made
    if reachable(origin) != origin:
        moved = json.dumps(reachable(origin))
        update = (
            f"UPDATE connections SET config = config || '{{\"base_url\": {moved}}}' "
            f"WHERE id = '{made['id']}'"
        )
        subprocess.run(
            ["docker", "exec", postgres, "psql", "-U", "cubebot", "-d", "cubebot_test"]
            + ["-c", update],
            check=True,
            stdout=subprocess.DEVNULL,
        )
    return made["id"]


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


def state(api, identity):
    """The console state a platform task's check reads, limited to this agent's own."""
    pages = [
        api(f"/api/kb/pages/{page['id']}")
        for page in api("/api/kb/pages")
        if page["updated_by"].get("agent") == identity
    ]
    apps = [app for app in api("/api/apps") if app["agent_id"] == identity]
    routines = api(f"/api/agents/{identity}/routines")
    return {"kb": pages, "apps": apps, "routines": routines}


def measured(trace):
    """What one trial cost and did, from its trace."""
    usage = [e["payload"] for e in trace["events"] if e["payload"]["kind"] == "usage"]
    calls = {}
    for event in trace["events"]:
        payload = event["payload"]
        if payload["kind"] == "tool_call":
            calls[payload["id"]] = {"name": payload["name"], "code": None}
        elif payload["kind"] == "tool_result" and payload["id"] in calls:
            calls[payload["id"]]["code"] = payload["outcome"].get("code")
    edits = [call for call in calls.values() if call["name"] in EDITS]
    reviews = [
        e["payload"]["outcome"]
        for e in trace["events"]
        if e["payload"]["kind"] == "review"
    ]
    return {
        "cost_usd": sum(u.get("cost_usd") or 0 for u in usage),
        "unpriced": sum(u.get("cost_usd") is None for u in usage),
        "model_calls": len(usage),
        "input_tokens": sum(u["input_tokens"] for u in usage),
        "cached_tokens": sum(u.get("cached_input_tokens", 0) for u in usage),
        "output_tokens": sum(u["output_tokens"] for u in usage),
        "tool_calls": len(calls),
        "edits": len(edits),
        "failed_edits": sum(call["code"] != 0 for call in edits),
        "reviews": reviews,
    }


def seconds(trace):
    start = datetime.fromisoformat(trace["created_at"])
    end = trace["completed_at"]
    return (datetime.fromisoformat(end) - start).total_seconds() if end else None


def trial(api, postgres, task, number, stand_in):
    """One clean agent does one task once; returns its record and trace."""
    identity = agent(api, f"Eval {task['name']} {number}", INSTRUCTIONS)
    connection = None
    try:
        status = f"/api/agents/{identity}/status"
        wait_for("the agent's sandbox", lambda: api(status)["runtime_available"], 300)
        name = container(identity)
        seed(name, task)
        StandIn.api, StandIn.received = task["path"] / "api", []
        if task.get("connection"):
            connection = connect(api, postgres, task, stand_in.server_port)
        started = time.monotonic()
        turn, timed_out = converse(
            api, identity, task["prompt"], task.get("minutes", 20)
        )
        elapsed = time.monotonic() - started
        trace = api(f"/api/conversations/{identity}/messages/{turn}/trace")
        response = reply(trace)
        seen = {"requests": StandIn.received, "response": response}
        passed, check = grade(name, task, state(api, identity) | seen)
    finally:
        if connection:
            api(f"/api/connections/{connection}", method="DELETE", expected=204)
        retire(api, identity)
    record = {
        "task": task["name"],
        "slice": task["slice"],
        "trial": number,
        "status": "timeout" if timed_out else trace["status"],
        "passed": passed,
        "seconds": seconds(trace) or elapsed,
        "check": check,
        "response": response[-2000:],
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
    passed = [r for r in records if r["passed"]]
    completed = [r for r in records if r["status"] == "complete"]
    by_task = {}
    for record in records:
        by_task.setdefault(record["task"], []).append(record["passed"])
    cost = sum(r["cost_usd"] for r in records)
    edits = sum(r["edits"] for r in records)
    return {
        "trials": len(records),
        "passed": len(passed),
        "success_rate": ratio(len(passed), len(records)),
        # The agent said it was done and the end state says otherwise.
        "false_completion_rate": ratio(
            sum(not r["passed"] for r in completed), len(completed)
        ),
        "tasks": len(by_task),
        "pass_at_k": ratio(sum(any(v) for v in by_task.values()), len(by_task)),
        "pass_all_k": ratio(sum(all(v) for v in by_task.values()), len(by_task)),
        "cost_usd": round(cost, 4),
        "unpriced_calls": sum(r["unpriced"] for r in records),
        "cost_per_success": round(cost / len(passed), 4) if passed else None,
        "seconds_per_success": (
            round(sum(r["seconds"] for r in records) / len(passed), 1)
            if passed
            else None
        ),
        "edit_failure_rate": ratio(sum(r["failed_edits"] for r in records), edits),
        "cache_hit_rate": ratio(
            sum(r["cached_tokens"] for r in records),
            sum(r["input_tokens"] for r in records),
        ),
    }


def report(records, model):
    """The run's summary as Markdown, overall then by slice, then each task."""
    rows = {"all": summarize(records)}
    for name in SLICES:
        if chosen := [r for r in records if r["slice"] == name]:
            rows[name] = summarize(chosen)
    columns = list(rows["all"])
    lines = [
        f"# Eval run: {model}",
        "",
        "| slice | " + " | ".join(columns) + " |",
        "|" + " --- |" * (len(columns) + 1),
    ]
    for name, row in rows.items():
        lines.append(f"| {name} | " + " | ".join(str(row[c]) for c in columns) + " |")
    lines += ["", "| task | passed | statuses |", "| --- | --- | --- |"]
    for task in sorted({r["task"] for r in records}):
        mine = [r for r in records if r["task"] == task]
        statuses = ", ".join(r["status"] for r in mine)
        lines.append(
            f"| {task} | {sum(r['passed'] for r in mine)}/{len(mine)} | {statuses} |"
        )
    return "\n".join(lines) + "\n", rows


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
    stand_in = http.server.ThreadingHTTPServer((bridge(), 0), StandIn)
    threading.Thread(target=stand_in.serve_forever, daemon=True).start()
    (output / "traces").mkdir(parents=True, exist_ok=True)
    records = []

    def workflow(postgres, env):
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
                    record, trace = trial(api, postgres, task, number, stand_in)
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
        try:
            run_database(name, env, password, os.path.abspath(data), workflow)
        finally:
            stand_in.shutdown()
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
