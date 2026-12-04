set -euo pipefail
cd shop
python3 - <<'PY'
import csv, sqlite3
from pathlib import Path

want = [("Carla", 210.00), ("Ana", 200.50), ("Elisa", 199.99)]
db = sqlite3.connect("shop.db")
rows = db.execute(Path("top_customers.sql").read_text()).fetchall()
assert [row[0] for row in rows] == [name for name, _ in want], rows
with open("top_customers.csv", newline="") as file:
    lines = list(csv.reader(file))
assert [cell.strip().lower() for cell in lines[0]] == ["name", "total"], lines[0]
assert len(lines) == 4, lines
for (name, total), line in zip(want, lines[1:]):
    assert line[0].strip() == name and line[1].strip() == f"{total:.2f}", line
PY
