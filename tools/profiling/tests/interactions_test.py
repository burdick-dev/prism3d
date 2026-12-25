"""Run the interaction report step with the four sandboxes' artifact layout."""

import json
import os
import subprocess
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.workflows import load, step


class InteractionEvidence(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.temp = Path(directory.name)
        self.report = self.temp / "interactions.json"
        jobs = load(".github/workflows/interaction-evidence.yml")["jobs"]
        self.command = step(jobs["upload"], name="Combine the four named benchmark series")["run"]
        self.cells = jobs["measure"]["strategy"]["matrix"]["include"]
        for cell in self.cells:
            self.write(cell["app"], cell["app"])

    def write(self, app: str, name: str) -> None:
        directory = self.temp / "reports" / f"interaction-{app}"
        directory.mkdir(parents=True, exist_ok=True)
        report = {
            "format": "repowise-evidence-v1",
            "kind": "benchmark",
            "tool": {"name": "playwright"},
            "benchmarks": [{"name": name, "median": 30, "unit": "ms"}],
        }
        (directory / "repowise-benchmark.json").write_text(json.dumps(report))

    def combine(self) -> int:
        env = {"RUNNER_TEMP": str(self.temp), "PATH": os.environ["PATH"]}
        return subprocess.run(["bash", "-e", "-c", self.command], env=env, capture_output=True, check=False).returncode

    def test_only_the_three_owners_and_combined_sqlite_workshop_run(self) -> None:
        self.assertCountEqual(
            [(cell["app"], cell["sandbox"]) for cell in self.cells],
            [("printers", "printers"), ("filament", "standalone"), ("projects", "projects"), ("workshop", "composed")],
        )

    def test_the_four_interactions_remain_independent_series_in_one_upload(self) -> None:
        self.assertEqual(self.combine(), 0)
        report = json.loads(self.report.read_text())
        self.assertEqual((report["format"], report["kind"]), ("repowise-evidence-v1", "benchmark"))
        self.assertCountEqual(
            report["benchmarks"],
            [{"name": app, "median": 30, "unit": "ms"} for app in ("printers", "filament", "projects", "workshop")],
        )

    def test_a_missing_or_duplicate_series_cannot_replace_the_last_complete_run(self) -> None:
        path = self.temp / "reports/interaction-workshop/repowise-benchmark.json"
        path.unlink()
        self.assertNotEqual(self.combine(), 0)
        self.write("workshop", "printers")
        self.assertNotEqual(self.combine(), 0)
        self.write("workshop", "workshop")
        self.assertEqual(self.combine(), 0)
