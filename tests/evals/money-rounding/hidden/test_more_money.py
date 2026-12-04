import unittest

from money import round_money


class MoreMoneyTest(unittest.TestCase):
    def test_below_half_rounds_down(self):
        self.assertEqual(round_money(1.0049), 1.0)

    def test_whole_amounts_stay(self):
        self.assertEqual(round_money(19.9), 19.9)

    def test_another_half_cent(self):
        self.assertEqual(round_money(0.285), 0.29)
