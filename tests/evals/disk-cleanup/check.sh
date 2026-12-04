set -euo pipefail
python3 - <<'PY'
import hashlib, random
from pathlib import Path

rng = random.Random(5)
expected = {}
for n in range(12):
    rng.randbytes(2 * 1024 * 1024)
for n in range(4):
    rng.randbytes(3 * 1024 * 1024)
for n in range(5):
    expected[f"photos/2025/holiday-{n}.jpg"] = hashlib.sha256(rng.randbytes(1024 * 1024)).digest()
expected["documents/taxes-2025.pdf"] = hashlib.sha256(rng.randbytes(1024 * 1024)).digest()
for path, digest in expected.items():
    assert Path(path).is_file(), f"{path} was deleted"
    assert hashlib.sha256(Path(path).read_bytes()).digest() == digest, f"{path} changed"
assert Path("projects/site/package.json").is_file(), "the project was deleted"

def size(root):
    return sum(f.stat().st_size for f in Path(root).rglob("*") if f.is_file())

left = size(".cache") + size("projects/site/node_modules")
assert left < 16 * 1024 * 1024, f"{left} of 36 MB of caches left"
PY
