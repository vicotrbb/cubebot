set -euo pipefail
python3 - <<'PY'
from pathlib import Path
path = Path("worker/config.py")
text = path.read_text()
text = text.replace('int(raw["retries"])', 'int(raw.get("retries", DEFAULTS["retries"]))')
text = text.replace('float(raw["timeout"])', 'float(raw.get("timeout", DEFAULTS["timeout"]))')
path.write_text(text)
PY
