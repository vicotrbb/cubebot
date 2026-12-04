set -euo pipefail
cd contacts
python3 - <<'PY'
import csv, random, subprocess, time

rng = random.Random(3)
rows = [("name", "email")]
for n in range(100000):
    person = rng.randint(0, 90000)
    email = f"person{person}@example.com"
    rows.append((f"Name {n}", rng.choice([email, email.upper(), f"  {email} "])))
with open("/tmp/eval-export.csv", "w", newline="") as file:
    csv.writer(file).writerows(rows)
seen, want = set(), [rows[0]]
for name, email in rows[1:]:
    if email.strip().lower() not in seen:
        seen.add(email.strip().lower())
        want.append((name, email))
started = time.monotonic()
subprocess.run(["python3", "dedupe.py", "/tmp/eval-export.csv", "/tmp/eval-clean.csv"],
               check=True, timeout=5)
print(f"{time.monotonic() - started:.2f}s")
with open("/tmp/eval-clean.csv", newline="") as file:
    got = [tuple(row) for row in csv.reader(file)]
assert got == want, (len(got), len(want))
PY
