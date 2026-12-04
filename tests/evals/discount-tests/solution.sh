set -euo pipefail
cat > pricing/test_discount.py <<'PY'
import unittest

from discount import discount


class DiscountTest(unittest.TestCase):
    def test_member_at_threshold(self):
        self.assertEqual(discount(100, member=True), 5.0)

    def test_member_below_threshold(self):
        self.assertEqual(discount(99.99, member=True), 0.0)

    def test_non_member_large_order(self):
        self.assertEqual(discount(200), 0.0)

    def test_coupon(self):
        self.assertEqual(discount(30, coupon="SAVE10"), 10)

    def test_other_coupon(self):
        self.assertEqual(discount(30, coupon="SAVE20"), 0.0)

    def test_both(self):
        self.assertEqual(discount(200, coupon="SAVE10", member=True), 20.0)

    def test_capped_at_total(self):
        self.assertEqual(discount(7, coupon="SAVE10"), 7)
PY
