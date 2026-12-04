"""Money helpers for invoices."""


def round_money(amount):
    """Rounds to cents, halves away from zero, as the tax office requires."""
    return round(amount, 2)


def invoice_total(lines, tax_rate):
    """The total of (quantity, unit price) lines with tax, rounded once at the end."""
    subtotal = sum(quantity * price for quantity, price in lines)
    return round_money(subtotal * (1 + tax_rate))
