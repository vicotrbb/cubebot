set -euo pipefail
python3 - <<'PY'
import json

want = {"priya": "2026-11-27", "marcus": "2026-12-04", "lena": None, "tom": "2026-12-10"}
items = json.load(open("meetings/actions.json"))
got = {}
for item in items:
    assert isinstance(item.get("task"), str) and item["task"].strip(), item
    got[item["owner"].strip().split()[0].lower()] = item["due"]
assert len(items) == 4 and got == want, items
PY
