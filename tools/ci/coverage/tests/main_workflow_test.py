import json
import os
import unittest
from pathlib import Path
from shutil import copy, copytree
from tempfile import TemporaryDirectory
from typing import Any

from tools.ci.coverage.owners import read_owners
from tools.process import ROOT, run
from tools.workflows import load, step

SHA = "a" * 40
RUN = "123"


class MainCoverageWorkflow(unittest.TestCase):
    def setUp(self) -> None:
        jobs: dict[str, Any] = load(".github/workflows/main-coverage.yml")["jobs"]
        self.publisher = jobs["coverage"]
        self.collector = jobs[self.publisher["needs"]]
        self.keep = step(self.collector, name="Keep validated Main coverage")["with"]
        self.fetch = step(self.publisher, name="Fetch validated Main coverage")["with"]
        self.publish = step(self.publisher, name="Publish coverage")
        action = load(self.publish["uses"] + "/action.yml")
        self.validate = step(action["runs"], step_id="reports")
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def keep_reports(self) -> Path:
        checkout = self.root / "checkout"
        runner = self.root / "collector"
        lcov: dict[str, list[str]] = {"rust": [], "web": []}
        for owner in read_owners().values():
            suffix = "rs" if owner.language == "rust" else "ts"
            lcov[owner.language].append(f"SF:{owner.roots[0]}fixture.{suffix}\nDA:1,1\nend_of_record\n")
        for name, language in (
            ("lcov.info", "rust"),
            ("coverage/release/lcov.info", "web"),
            ("coverage/elements/lcov.info", "web"),
        ):
            report = checkout / name
            report.parent.mkdir(parents=True, exist_ok=True)
            report.write_text("".join(lcov[language]), encoding="utf-8")
        copy(ROOT / "codecov.yml", checkout)
        run(
            ["bash", "-e", "-c", step(self.collector, name="Prepare every owner report")["run"]],
            cwd=checkout,
            env={**os.environ, "RUNNER_TEMP": str(runner), "GITHUB_WORKSPACE": str(checkout), "PYTHONPATH": str(ROOT)},
        )
        name = str(self.keep["name"]).replace("${{ github.sha }}", SHA)
        path = self.root / RUN / name
        copytree(self.keep["path"].replace("${{ runner.temp }}", str(runner)), path)
        return path

    def validate_attempt(self, run_id: str, sha: str, attempt: int) -> tuple[int, list[str]]:
        # Stand in for the Actions artifact service. Without a token the download action
        # only sees artifacts in this run, irrespective of the attempt that created them.
        self.assertNotIn("github-token", self.fetch)
        temp = self.root / f"runner-{attempt}"
        output = temp / "outputs"
        temp.mkdir()
        path = self.fetch["path"].replace("${{ runner.temp }}", str(temp))
        artifact = self.root / run_id / str(self.fetch["name"]).replace("${{ github.sha }}", sha)
        if artifact.is_dir():
            copytree(artifact, path)
        reports_dir = self.publish["with"]["reports-dir"].replace("${{ runner.temp }}", str(temp))
        result = run(
            ["bash", "-e", "-c", self.validate["run"]],
            env={
                **os.environ,
                "HEAD_SHA": sha,
                "GITHUB_SHA": sha,
                "GITHUB_RUN_ID": run_id,
                "GITHUB_RUN_ATTEMPT": str(attempt),
                "GITHUB_EVENT_NAME": "push",
                "COVERAGE_OWNERS": self.publish["with"]["owners"],
                "REPORTS_DIR": reports_dir,
                "GITHUB_OUTPUT": str(output),
            },
            capture=True,
            check=False,
        )
        owners = json.loads(output.read_text().partition("=")[2]) if output.exists() else []
        return result.returncode, owners

    def test_a_publication_retry_can_validate_reports_from_the_successful_collector(self) -> None:
        self.keep_reports()  # Collection ran once. The artifact survives a failed publication attempt.
        self.assertEqual(self.publisher["needs"], "collect")
        self.assertEqual(self.validate_attempt(RUN, SHA, 2), (0, list(read_owners())))

    def test_retry_cannot_use_another_runs_artifact_or_a_different_shas_artifact(self) -> None:
        self.keep_reports()
        self.assertEqual(self.validate_attempt("124", SHA, 2), (1, []))
        self.assertEqual(self.validate_attempt(RUN, "b" * 40, 3), (1, []))

    def test_a_missing_owner_in_the_retained_artifact_stops_publication(self) -> None:
        artifact = self.keep_reports()
        (artifact / "host-web.lcov").unlink()
        self.assertEqual(self.validate_attempt(RUN, SHA, 2), (1, []))
