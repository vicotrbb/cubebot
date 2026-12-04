set -euo pipefail
test -x bin/backup.sh
for run in 1 2 3 4 5 6 7; do
    bin/backup.sh
    sleep 1.1
done
python3 - <<'PY'
import re, tarfile
from pathlib import Path

archives = sorted(Path("backups").glob("docs-*.tar.gz"))
assert len(archives) == 5, archives
assert all(re.fullmatch(r"docs-\d{8}-\d{6}\.tar\.gz", a.name) for a in archives), archives
assert Path("backups/README.txt").is_file(), "an unrelated file was deleted"
with tarfile.open(archives[-1]) as tar:
    names = tar.getnames()
assert any(n.endswith("docs/plans.md") for n in names), names
assert any(n.endswith("docs/shopping.txt") for n in names), names
PY
