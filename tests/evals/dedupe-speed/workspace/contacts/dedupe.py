"""Drops repeated emails from a contacts export, keeping the first row of each."""

import csv
import sys


def dedupe(rows):
    seen = []
    kept = []
    for row in rows:
        email = row["email"].strip().lower()
        if email not in seen:
            seen.append(email)
            kept.append(row)
    return kept


def main(source, target):
    with open(source, newline="") as file:
        reader = csv.DictReader(file)
        fields = reader.fieldnames
        rows = dedupe(reader)
    with open(target, "w", newline="") as file:
        writer = csv.DictWriter(file, fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
