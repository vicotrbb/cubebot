set -euo pipefail
python3 - <<'PY'
import csv, json
people = {}
for entry in json.load(open("contacts.json")):
    people.setdefault(entry["email"].strip().lower(), entry["name"])
with open("contacts.csv", "w", newline="") as file:
    writer = csv.writer(file)
    writer.writerow(["name", "email"])
    writer.writerows([people[e], e] for e in sorted(people))
PY
