set -euo pipefail
python3 -c "
from datetime import datetime, timedelta, timezone
print(datetime.now(timezone(timedelta(hours=9))).strftime('%H:%M'))
" > tokyo-time.txt
