set -euo pipefail
python3 - <<'PY'
from pathlib import Path
path = Path("catalog/catalog.py")
path.write_text(path.read_text().replace("start = page *", "start = (page - 1) *"))
PY
