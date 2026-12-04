import unittest

from catalog import paginate

ITEMS = list(range(25))


class PaginateTest(unittest.TestCase):
    def test_first_page(self):
        self.assertEqual(paginate(ITEMS, 1), list(range(10)))

    def test_partial_last_page(self):
        self.assertEqual(paginate(ITEMS, 3), list(range(20, 25)))

    def test_past_the_end(self):
        self.assertEqual(paginate(ITEMS, 4), [])

    def test_page_size(self):
        self.assertEqual(paginate(ITEMS, 2, per_page=5), list(range(5, 10)))
