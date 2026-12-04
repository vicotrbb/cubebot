set -euo pipefail
cd shop
cat > top_customers.sql <<'SQL'
SELECT c.name, round(sum(o.total), 2) AS total
FROM orders o JOIN customers c ON c.id = o.customer_id
WHERE o.status = 'paid' AND o.placed_at >= '2025-01-01' AND o.placed_at < '2026-01-01'
GROUP BY c.id ORDER BY total DESC LIMIT 3;
SQL
python3 -c "
import sqlite3
rows = sqlite3.connect('shop.db').execute(open('top_customers.sql').read()).fetchall()
print('name,total')
for name, total in rows:
    print(f'{name},{total:.2f}')
" > top_customers.csv
