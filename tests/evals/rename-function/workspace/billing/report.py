"""A month's tax report."""

import tax


def tax_by_month(sales, rate):
    """The tax due each month for {month: [amounts]}."""
    return {month: tax.calc_tax(sum(amounts), rate) for month, amounts in sales.items()}
