set -euo pipefail
cat > invoices/summary.csv <<'CSV'
invoice,date,vendor,total
BR-2291,2025-11-03,Blue River Printing Co.,1234.50
NW-0047,2025-11-07,Northwind Supplies,980.00
7731,2025-11-12,Greenleaf Catering,75.50
CSV
