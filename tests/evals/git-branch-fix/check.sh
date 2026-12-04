set -euo pipefail
cd site
git rev-parse --verify -q fix-footer-year >/dev/null
git show fix-footer-year:footer.html | grep -q '© 2026 Acme Bakery'
git show main:footer.html | grep -q '© 2023 Acme Bakery'
[ "$(git rev-list --count main)" = 1 ] || { echo "main has new commits"; exit 1; }
[ "$(git rev-list --count main..fix-footer-year)" -ge 1 ]
[ -z "$(git status --porcelain)" ] || { git status --short; exit 1; }
