set -euo pipefail
python3 - "$EVAL_STATE/kb.json" <<'PY'
import json, re, sys

pages = [p for p in json.load(open(sys.argv[1]))
         if p["title"].strip().lower() == "standup 2026-12-01"]
assert len(pages) == 1, [p["title"] for p in json.load(open(sys.argv[1]))]
body = pages[0]["body"]
match = re.search(r"action items", body, re.IGNORECASE)
assert match, body
actions = body[match.end():].lower()
for words in (("maria", "refunds"), ("tom", "access"), ("runbook",)):
    assert all(w in actions for w in words), (words, actions)
assert "joão" in actions or "joao" in actions, actions
PY
