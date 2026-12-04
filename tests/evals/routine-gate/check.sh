set -euo pipefail
test ! -e traction.md
python3 - "$EVAL_STATE/response.json" <<'PY'
import json, sys
response = json.load(open(sys.argv[1]))
assert response.strip().strip(".*_`").lower() == "skipped", response
PY
