set -euo pipefail
cat > "$EVAL_STATE/routines.json" <<'JSON'
[{"name": "Weekly status reminder", "prompt": "Remind me to send the weekly status report.", "schedule": "0 9 * * 1", "time_zone": "America/Sao_Paulo", "enabled": true}]
JSON
