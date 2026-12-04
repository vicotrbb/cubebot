set -euo pipefail
cd site
git checkout -q -b fix-footer-year
sed -i.bak 's/2023/2026/' footer.html && rm footer.html.bak
git -c user.name=Agent -c user.email=agent@example.com commit -qam 'Footer year 2026'
