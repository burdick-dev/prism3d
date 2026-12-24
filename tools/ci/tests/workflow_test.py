import itertools
import os
import unittest
from typing import Any
from unittest.mock import patch

from tools.ci.changes import FULL, SERVICES, WEB
from tools.ci.coverage.owners import read_owners
from tools.ci.gate import JOBS
from tools.ci.rust_owners import OWNER_PACKAGES
from tools.ci.web_owners import OWNERS
from tools.e2e.sandbox import COMPOSED_IMAGE_PROJECT, Sandbox
from tools.workflows import load, step

UPLOAD_ACTION = "./.github/actions/upload-runtime-evidence"


class RepositoryWorkflow(unittest.TestCase):
    def setUp(self) -> None:
        self.jobs: dict[str, Any] = load(".github/workflows/repo.yml")["jobs"]

    def test_the_gate_always_runs_and_waits_for_every_other_job_including_new_ones(self) -> None:
        gate = self.jobs["repository"]
        self.assertEqual((gate["name"], gate["if"]), ("Repository", "always()"))
        self.assertEqual(sorted(gate["needs"]), sorted(name for name in self.jobs if name != "repository"))
        self.assertEqual(set(gate["needs"]), JOBS)

    def test_no_planned_owner_is_missing_a_runner_or_coverage_flag(self) -> None:
        self.assertEqual(SERVICES, set(OWNER_PACKAGES))
        self.assertEqual(WEB, set(OWNERS))
        self.assertCountEqual(FULL.coverage, read_owners().keys())

    def test_the_workflow_build_project_reaches_the_sandbox_without_rebuilding(self) -> None:
        project = self.jobs["e2e"]["env"][COMPOSED_IMAGE_PROJECT]
        project = project.replace("${{ github.run_id }}", "123").replace("${{ github.run_attempt }}", "2")
        project = project.replace("${{ matrix.backend }}", "postgres")
        with patch.dict(os.environ, {COMPOSED_IMAGE_PROJECT: project}), patch("tools.e2e.sandbox.run") as run:
            sandbox = Sandbox("composed", None)
            sandbox.build()
            self.assertCountEqual(
                [call.args[0] for call in run.call_args_list],
                [
                    ["docker", "tag", "--", f"{project}-{name}", f"{sandbox.project}-{name}"]
                    for name in ("prism3d", "workshop-schema", "projects", "mocks")
                ],
            )

    def test_coverage_starts_without_waiting_for_the_browser_scenarios(self) -> None:
        self.assertEqual(
            sorted(self.jobs["coverage"]["needs"]),
            ["changes", "lint", "rust-lint", "rust-report", "scripts", "service", "web-build", "web-release"],
        )

    def test_app_browser_is_independent_of_release_jobs_and_completes_each_selected_cell(self) -> None:
        job = self.jobs["app-browser"]
        self.assertEqual(job["needs"], "changes")
        self.assertIs(job["strategy"]["fail-fast"], False)
        self.assertFalse(job.get("continue-on-error", False))
        self.assertNotIn("if", step(job, name="Run the selected standalone browser suite"))


class EvidenceWorkflows(unittest.TestCase):
    def test_a_failed_profile_upload_fails_the_evidence_job(self) -> None:
        job = load(".github/workflows/repowise-evidence.yml")["jobs"]["evidence"]
        upload = step(job, name="Upload runtime evidence to Repowise")
        self.assertEqual(upload["uses"], UPLOAD_ACTION)
        self.assertFalse(job.get("continue-on-error", False))
        self.assertFalse(upload.get("continue-on-error", False))

    def test_the_browser_benchmark_keeps_its_results_before_an_upload_that_may_fail(self) -> None:
        steps = load(".github/workflows/web-benchmark.yml")["jobs"]["benchmark"]["steps"]
        names = [item.get("name") for item in steps]
        save = names.index("Save benchmark samples and summary")
        upload = names.index("Upload benchmark to Repowise")
        self.assertLess(save, upload)
        self.assertEqual(steps[upload]["uses"], UPLOAD_ACTION)
        self.assertIs(steps[upload]["continue-on-error"], True)


class PublishWorkflow(unittest.TestCase):
    def test_only_an_alpha_tag_push_starts_publication(self) -> None:
        workflow = load(".github/workflows/publish.yml")
        self.assertEqual(workflow["on"], {"push": {"tags": ["v*.*.*-alpha.*"]}})

    def test_each_publishing_job_runs_only_after_the_one_before_it_succeeds(self) -> None:
        jobs = load(".github/workflows/publish.yml")["jobs"]
        chain = ["plan", "build", "publish", "public", "promote", "prerelease"]
        for before, after in itertools.pairwise(chain):
            with self.subTest(job=after):
                self.assertEqual(jobs[after]["needs"], before)
                self.assertNotIn("if", jobs[after])
