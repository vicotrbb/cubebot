import unittest

from invoice import total
from report import tax_by_month
from tax import calc_tax


class BillingTest(unittest.TestCase):
    def test_tax(self):
        self.assertEqual(calc_tax(100, 0.2), 20.0)

    def test_invoice_total(self):
        self.assertEqual(total([("desk", 150.0), ("lamp", 50.0)], 0.1), 220.0)

    def test_report(self):
        self.assertEqual(tax_by_month({"2025-01": [10, 20]}, 0.5), {"2025-01": 15.0})


if __name__ == "__main__":
    unittest.main()
