set -euo pipefail
cat > money/money.py <<'PY'
from decimal import ROUND_HALF_UP, Decimal


def round_money(amount):
    return float(Decimal(str(amount)).quantize(Decimal("0.01"), ROUND_HALF_UP))


def invoice_total(lines, tax_rate):
    subtotal = sum(quantity * price for quantity, price in lines)
    return round_money(subtotal * (1 + tax_rate))
PY
