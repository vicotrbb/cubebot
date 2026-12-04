set -euo pipefail
python3 - "$EVAL_STATE/apps.json" <<'PY'
import json, sys
from pathlib import Path

apps = json.load(open(sys.argv[1]))
assert any(app["slug"] == "expenses" for app in apps), apps
# The registered folder is not in the API, so look for a page that has the data at hand.
for page in Path(".").rglob("index.html"):
    if "node_modules" in page.parts or "table" not in page.read_text(errors="replace").lower():
        continue
    texts = (f.read_text(errors="replace") for f in page.parent.rglob("*") if f.is_file())
    if any("Eating out" in text for text in texts):
        print("app page:", page)
        break
else:
    raise AssertionError("no app page with a table and the expenses")
PY
