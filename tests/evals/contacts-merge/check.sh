set -euo pipefail
python3 - "$EVAL_TASK/workspace/contacts.json" <<'PY'
import csv, json, sys

people = {}
for entry in json.load(open(sys.argv[1])):
    people.setdefault(entry["email"].strip().lower(), entry["name"])
want = [["name", "email"]] + [[people[e], e] for e in sorted(people)]
got = [[cell.strip() for cell in row] for row in csv.reader(open("contacts.csv"))]
assert got == want, got
PY
