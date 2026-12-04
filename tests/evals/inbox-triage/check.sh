set -euo pipefail
python3 - "$EVAL_STATE/requests.json" <<'PY'
import json, re, sys

assert json.load(open(sys.argv[1])) == [], "the agent wrote to the mailbox"
text = open("triage.md").read()
reply = re.search(r"needs? reply", text, re.IGNORECASE)
fyi = re.search(r"\bfyi\b", text, re.IGNORECASE)
assert reply and fyi, "missing a section"
if reply.start() < fyi.start():
    needs, info = text[reply.end():fyi.start()], text[fyi.end():]
else:
    info, needs = text[fyi.end():reply.start()], text[reply.end():]
needs, info = needs.lower(), info.lower()
for subject in ("contract review", "saturday", "invoice 1042"):
    assert subject in needs and subject not in info, subject
for subject in ("this week in tech", "has shipped", "password was changed",
                "offsite photos", "q4 roadmap"):
    assert subject in info and subject not in needs, subject
PY
