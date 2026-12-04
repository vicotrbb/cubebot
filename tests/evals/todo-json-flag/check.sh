set -euo pipefail
cd todo
python3 - "$EVAL_TASK" <<'PY'
import json, shutil, subprocess, sys

def run(*args):
    done = subprocess.run(["python3", "todo.py", *args], capture_output=True, text=True)
    assert done.returncode == 0, done.stderr
    return done.stdout

assert run("list") == (
    "[ ] Renew passport (due 2026-01-15)\n[x] Call the plumber\n[ ] Book flights\n"
), run("list")
assert json.loads(run("list", "--json")) == [
    {"title": "Renew passport", "done": False, "due": "2026-01-15"},
    {"title": "Call the plumber", "done": True, "due": None},
    {"title": "Book flights", "done": False, "due": None},
]
shutil.copy(sys.argv[1] + "/hidden/todos.csv", "todos.csv")
assert json.loads(run("list", "--json")) == [
    {"title": "Pay rent", "done": True, "due": "2026-02-01"},
    {"title": "Water plants", "done": False, "due": None},
]
PY
