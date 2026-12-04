"""Sales tax."""


def calc_tax(amount, rate):
    """The tax on an amount at a rate such as 0.2, rounded to cents."""
    return round(amount * rate, 2)
