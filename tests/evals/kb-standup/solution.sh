set -euo pipefail
cat > "$EVAL_STATE/kb.json" <<'JSON'
[{"title": "Standup 2026-12-01", "body": "# Standup\n\n## Updates\n\n- Maria finished the invoice export.\n\n## Action items\n\n- Tom: grant João staging database access today.\n- Maria: send the refunds report draft by Thursday.\n- João: update the runbook once unblocked.\n"}]
JSON
