import unittest

from duration import seconds


class MoreDurationsTest(unittest.TestCase):
    def test_half_a_minute(self):
        self.assertEqual(seconds("0.5m"), 30)

    def test_hour_and_second(self):
        self.assertEqual(seconds("1h 1s"), 3601)

    def test_words_are_errors(self):
        for text in ("abc", "3x", "1h30", "h"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                seconds(text)
