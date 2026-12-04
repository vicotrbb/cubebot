import json
import tempfile
import unittest
from pathlib import Path

import config


def load(settings):
    with tempfile.TemporaryDirectory() as directory:
        path = Path(directory) / "worker.json"
        path.write_text(json.dumps(settings))
        return config.load(str(path))


class LoadTest(unittest.TestCase):
    def test_defaults(self):
        self.assertEqual(
            load({"queue": "q"}), {"queue": "q", "retries": 3, "timeout": 30.0}
        )

    def test_given_values_win(self):
        loaded = load({"queue": "q", "retries": "5", "timeout": 2.5})
        self.assertEqual(loaded, {"queue": "q", "retries": 5, "timeout": 2.5})

    def test_only_timeout(self):
        self.assertEqual(load({"queue": "q", "timeout": 10})["retries"], 3)

    def test_queue_is_required(self):
        with self.assertRaises((KeyError, ValueError)):
            load({"retries": 1})
