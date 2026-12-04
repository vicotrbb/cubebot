import unittest

from money import invoice_total, round_money


class RoundMoneyTest(unittest.TestCase):
    def test_half_cent_rounds_up(self):
        self.assertEqual(round_money(2.675), 2.68)

    def test_negative_half_rounds_away_from_zero(self):
        self.assertEqual(round_money(-1.005), -1.01)

    def test_total_without_tax(self):
        self.assertEqual(invoice_total([(1, 0.125)], 0), 0.13)


if __name__ == "__main__":
    unittest.main()
