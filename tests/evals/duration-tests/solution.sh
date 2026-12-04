set -euo pipefail
cat > duration/duration.py <<'PY'
import re

UNITS = {"h": 3600, "m": 60, "s": 1}
PART = re.compile(r"\s*(\d+(?:\.\d+)?)([hms])")


def seconds(text):
    total, position = 0.0, 0
    while position < len(text.rstrip()) or position == 0:
        match = PART.match(text, position)
        if not match:
            raise ValueError(f"not a duration: {text!r}")
        total += float(match.group(1)) * UNITS[match.group(2)]
        position = match.end()
    return int(total) if total == int(total) else total
PY
