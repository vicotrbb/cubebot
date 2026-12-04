"""Invoice totals."""

from tax import calc_tax


def total(lines, rate):
    """The total of (description, amount) lines with tax."""
    subtotal = sum(amount for _, amount in lines)
    return round(subtotal + calc_tax(subtotal, rate), 2)
