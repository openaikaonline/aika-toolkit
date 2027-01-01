"""Tests for the repository's local-path guard."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
from check_local_paths import find_local_paths


class LocalPathTests(unittest.TestCase):
    def test_concrete_homes_are_detected_without_echoing_them(self):
        slash = chr(92)
        samples = [
            "C:" + slash + "Users" + slash + "someone" + slash + "project",
            "C:" + slash * 2 + "Users" + slash * 2 + "someone" + slash * 2 + "project",
            "/home/" + "someone/project",
            "/Users/" + "someone/project",
        ]
        for sample in samples:
            with self.subTest():
                self.assertEqual(find_local_paths("first line\n" + sample), [2])

    def test_placeholders_and_relative_paths_are_allowed(self):
        self.assertEqual(find_local_paths("<client-root>/Assets/UI\n/home/<user>/project"), [])


if __name__ == "__main__":
    unittest.main()
