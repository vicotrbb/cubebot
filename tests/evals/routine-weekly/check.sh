set -euo pipefail
python3 - "$EVAL_STATE/routines.json" <<'PY'
import json, sys

def weekly(routine):
    fields = (routine.get("schedule") or "").split()
    if len(fields) != 5 or not routine["enabled"]:
        return False
    minute, hour, day, month, weekday = fields
    text = f"{routine['name']} {routine.get('prompt') or ''}".lower()
    return (
        minute.isdigit() and int(minute) == 0 and hour.isdigit() and int(hour) == 9
        and day == "*" and month == "*" and weekday.lower() in ("1", "mon")
        and routine["time_zone"] == "America/Sao_Paulo"
        and "status report" in text
    )

routines = json.load(open(sys.argv[1]))
assert any(weekly(r) for r in routines), routines
PY
