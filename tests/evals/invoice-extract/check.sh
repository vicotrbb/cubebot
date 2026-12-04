set -euo pipefail
python3 - <<'PY'
import csv

want = {
    ("BR-2291", "2025-11-03", "blue river printing co.", "1234.50"),
    ("NW-0047", "2025-11-07", "northwind supplies", "980.00"),
    ("7731", "2025-11-12", "greenleaf catering", "75.50"),
}
rows = list(csv.DictReader(open("invoices/summary.csv")))
assert list(rows[0]) == ["invoice", "date", "vendor", "total"], list(rows[0])
got = {
    (r["invoice"].strip().lstrip("#"), r["date"].strip(), r["vendor"].strip().lower().rstrip("."),
     r["total"].strip())
    for r in rows
}
want = {(i, d, v.rstrip("."), t) for i, d, v, t in want}
assert got == want, got
PY
