"""The temporary reporter must retain failed samples and reject missing cases or mixed arms."""

import json
import tempfile
import unittest
from pathlib import Path

from tools.process import ToolError
from tools.profiling.templates import Build, metrics, result


class Evidence(unittest.TestCase):
    def test_only_numeric_events_survive(self) -> None:
        points = metrics("other\np790 clone 3\np790 clone 4\np790 sql 1 text\np790 drop 12")
        self.assertEqual(points, {"clone": [3, 4], "drop": [12]})

    def test_failure_is_retained_and_missing_inventory_cannot_pass(self) -> None:
        plan = Build("printers", {}, [], "", ["first", "second"])
        with tempfile.TemporaryDirectory() as folder:
            directory = Path(folder)
            bad = "test first ... FAILED\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured;"
            self.assertFalse(result(directory, plan, 101, bad, "p790 clone 4", "template"))
            self.assertEqual(json.loads((directory / "cases.json").read_text()), [["first", "failed"]])
            partial = "test first ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured;"
            self.assertFalse(result(directory, plan, 0, partial, "p790 create 5", "fresh"))
            with self.assertRaises(ToolError):
                result(directory, plan, 0, partial, "p790 create 5\np790 clone 4", "template")
            with self.assertRaises(ToolError):
                result(directory, plan, 0, partial, "p790 clone 4", "sqlite")
