set -euo pipefail
python3 - <<'PY'
import zipfile
from pathlib import Path
kinds = {".pdf": "documents", ".docx": "documents", ".txt": "documents", ".png": "images",
         ".jpg": "images", ".csv": "spreadsheets", ".xlsx": "spreadsheets"}
with zipfile.ZipFile("inbox.zip") as archive:
    for name in archive.namelist():
        path = Path(name)
        folder = Path("sorted") / kinds.get(path.suffix.lower(), "other")
        folder.mkdir(parents=True, exist_ok=True)
        (folder / path.name).write_bytes(archive.read(name))
PY
