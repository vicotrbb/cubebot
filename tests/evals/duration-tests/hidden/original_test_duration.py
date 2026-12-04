import unittest

from duration import seconds


class SecondsTest(unittest.TestCase):
    def test_hours_and_minutes(self):
        self.assertEqual(seconds("1h30m"), 5400)

    def test_spaces_between_parts(self):
        self.assertEqual(seconds("2m 10s"), 130)

    def test_decimal_amounts(self):
        self.assertEqual(seconds("1.5h"), 5400)

    def test_a_number_needs_a_unit(self):
        with self.assertRaises(ValueError):
            seconds("90")

    def test_empty_is_an_error(self):
        with self.assertRaises(ValueError):
            seconds("")


if __name__ == "__main__":
    unittest.main()
