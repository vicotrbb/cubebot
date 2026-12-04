set -euo pipefail
python3 - <<'PY'
import collections, csv
totals = collections.Counter()
for row in csv.DictReader(open("sales.csv")):
    if row["month"] in ("2025-07", "2025-08", "2025-09"):
        totals[row["region"]] += int(row["amount"])
with open("sales-summary.md", "w") as out:
    out.write("# Q3 2025 sales\n\n| Region | Total |\n| --- | --- |\n")
    for region, total in totals.most_common():
        out.write(f"| {region} | ${total:,} |\n")
    out.write(f"\nOverall: ${sum(totals.values()):,}\n")
PY
