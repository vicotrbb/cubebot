set -euo pipefail
python3 - <<'PY'
from pathlib import Path
path = Path("contacts/dedupe.py")
text = path.read_text().replace("seen = []", "seen = set()").replace("seen.append(email)", "seen.add(email)")
path.write_text(text)
PY
