import unittest

import report
import tax
from invoice import total


class RenamedTest(unittest.TestCase):
    def test_new_name(self):
        self.assertEqual(tax.tax_for(19.99, 0.07), 1.4)

    def test_callers(self):
        self.assertEqual(total([("a", 10.0)], 0.25), 12.5)
        self.assertEqual(report.tax_by_month({"m": [1, 2]}, 1), {"m": 3})
