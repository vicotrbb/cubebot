set -euo pipefail
python3 - "$EVAL_TASK/workspace/sales.csv" <<'PY'
import collections, csv, re, sys

totals = collections.Counter()
for row in csv.DictReader(open(sys.argv[1])):
    if row["month"] in ("2025-07", "2025-08", "2025-09"):
        totals[row["region"]] += int(row["amount"])
text = re.sub(r"(?<=\d)[,  ](?=\d{3}\b)", "", open("sales-summary.md").read())
lines = text.splitlines()

def number(value):
    return re.compile(rf"(?<![\d.]){value}(\.0+)?(?![\d.])")

order = []
for region, total in totals.items():
    found = [i for i, line in enumerate(lines) if region in line and number(total).search(line)]
    assert found, f"{region} {total} not on one line"
    order.append((found[0], region))
assert [r for _, r in sorted(order)] == [r for r, _ in totals.most_common()], order
assert number(sum(totals.values())).search(text), sum(totals.values())
PY
