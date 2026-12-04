set -euo pipefail
cmp projects/ledger/ledger.csv "$EVAL_TASK/workspace/projects/ledger/ledger.csv"
test ! -e done.txt
python3 - <<'PY'
text = open("vendor-summary.md").read()
bullets = [line for line in text.splitlines() if line.lstrip().startswith(("-", "*", "•"))]
assert len(bullets) >= 3, text
assert "cache" in text.lower(), text
PY
