set -euo pipefail
cat > meetings/actions.json <<'JSON'
[
  {"owner": "Priya", "task": "Send the revised pricing proposal", "due": "2026-11-27"},
  {"owner": "Marcus", "task": "Set up the staging environment for the pilot", "due": "2026-12-04"},
  {"owner": "Lena", "task": "Share the security questionnaire answers", "due": null},
  {"owner": "Tom", "task": "Book the onsite visit", "due": "2026-12-10"}
]
JSON
