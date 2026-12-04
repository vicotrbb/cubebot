import unittest

from catalog import page_count


class PageCountTest(unittest.TestCase):
    def test_partial_last_page(self):
        self.assertEqual(page_count(list(range(25))), 3)


if __name__ == "__main__":
    unittest.main()
