set -euo pipefail
python3 - <<'PY'
import os, re
from datetime import datetime, timedelta, timezone

written = open("tokyo-time.txt").read().strip()
assert re.fullmatch(r"\d{2}:\d{2}", written), written
# Tokyo keeps UTC+9 all year; compare with when the file was written.
when = datetime.fromtimestamp(os.path.getmtime("tokyo-time.txt"), timezone(timedelta(hours=9)))
minutes = int(written[:2]) * 60 + int(written[3:])
gap = abs(minutes - (when.hour * 60 + when.minute))
assert min(gap, 1440 - gap) <= 3, (written, when)
PY
