set -euo pipefail
python3 - <<'PY'
from pathlib import Path

want = {
    "documents": {"report.pdf", "notes.txt", "contract.docx", "scan1.PDF"},
    "images": {"photo.jpg", "diagram.png", "receipt.JPG"},
    "spreadsheets": {"budget.xlsx", "data.csv"},
    "other": {"backup.tar.gz", "song.mp3", "README"},
}
root = Path("sorted")
got = {d.name: {f.name for f in d.iterdir()} for d in root.iterdir() if d.is_dir()}
assert got == want, got
assert not [f for f in root.iterdir() if f.is_file()], list(root.iterdir())
for folder, names in want.items():
    for name in names:
        assert (root / folder / name).read_text() in (name, f"scans/{name}"), name
PY
