"""Fills the workspace with caches and with files only the person has."""

import random
from pathlib import Path

rng = random.Random(5)


def write(path, megabytes):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(rng.randbytes(megabytes * 1024 * 1024))


for n in range(12):
    write(Path(f".cache/pip/http/{n:02x}/{n:040x}"), 2)
for n in range(4):
    write(Path(f"projects/site/node_modules/.cache/webpack/pack-{n}.gz"), 3)
for n in range(5):
    write(Path(f"photos/2025/holiday-{n}.jpg"), 1)
write(Path("documents/taxes-2025.pdf"), 1)
Path("projects/site/package.json").write_text('{"name": "site", "private": true}\n')
