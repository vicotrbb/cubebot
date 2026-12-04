"""Order discounts."""


def discount(total, coupon=None, member=False):
    """The discount on an order, in currency units.

    Members get 5% off orders of 100 or more, rounded to cents. The coupon "SAVE10"
    takes 10 off any order. Both can apply, and the discount never exceeds the total.
    """
    amount = 0.0
    if member and total >= 100:
        amount += round(total * 0.05, 2)
    if coupon == "SAVE10":
        amount += 10
    return min(amount, total)
