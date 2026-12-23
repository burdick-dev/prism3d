import json
import unittest
from typing import Any

from tools.ci.gate import InvalidChangesError, Unexpected, intended_skips, unexpected

JOBS = (
    "scripts",
    "lint",
    "rust-lint",
    "rust-shard",
    "rust-build",
    "rust",
    "web-build",
    "web",
    "coverage",
)


def results(rust: bool, web: bool, *, apps: tuple[str, ...] = ()) -> dict[str, Any]:
    """Build the `needs` context a run reports when every job ends as the selection intends."""
    skipped = intended_skips(rust, web, app_browser=bool(apps))
    jobs: dict[str, Any] = {name: {"result": "skipped" if name in skipped else "success"} for name in JOBS}
    jobs["e2e"] = {"result": "skipped"}
    jobs["app-browser"] = {"result": "skipped" if "app-browser" in skipped else "success"}
    jobs["changes"] = {
        "result": "success",
        "outputs": {
            "rust": str(rust).lower(),
            "web": str(web).lower(),
            "browser-apps": json.dumps(apps),
        },
    }
    return jobs


class Gate(unittest.TestCase):
    def test_only_the_intended_skips_pass_for_each_selection(self) -> None:
        for rust, web in [(True, True), (True, False), (False, True), (False, False)]:
            with self.subTest(rust=rust, web=web):
                self.assertEqual(unexpected(results(rust, web)), [])

    def test_a_documentation_only_change_skips_the_suites_but_not_scripts_or_lint(self) -> None:
        self.assertEqual(
            intended_skips(rust=False, web=False, app_browser=False),
            frozenset({"rust-lint", "rust-shard", "rust-build", "web-build", "app-browser", "e2e", "coverage"}),
        )

    def test_a_web_only_change_with_local_only_e2e_still_requires_coverage(self) -> None:
        jobs = results(False, True)
        jobs["coverage"]["result"] = "skipped"
        self.assertEqual(unexpected(jobs), [Unexpected("coverage", "skipped", "success")])

    def test_any_required_job_that_fails_is_cancelled_or_is_skipped_blocks_the_gate(self) -> None:
        for state in ("failure", "cancelled", "skipped"):
            for name in (*JOBS, "changes"):
                with self.subTest(state=state, job=name):
                    jobs = results(True, True)
                    jobs[name]["result"] = state
                    self.assertEqual(unexpected(jobs), [Unexpected(name, state, "success")])

    def test_a_job_that_ran_when_it_should_have_been_skipped_blocks_the_gate(self) -> None:
        jobs = results(False, False)
        jobs["e2e"]["result"] = "success"
        self.assertEqual(unexpected(jobs), [Unexpected("e2e", "success", "skipped")])

    def test_a_job_added_to_the_workflow_is_required_without_changing_the_gate(self) -> None:
        jobs = results(True, True)
        jobs["new-job"] = {"result": "failure"}
        self.assertEqual(unexpected(jobs), [Unexpected("new-job", "failure", "success")])

    def test_browser_jobs_skip_when_no_apps_are_selected(self) -> None:
        jobs = results(False, True)
        self.assertEqual(unexpected(jobs), [])
        jobs["app-browser"]["result"] = "success"
        self.assertEqual(unexpected(jobs), [Unexpected("app-browser", "success", "skipped")])

    def test_failure_cancellation_and_unexpected_skip_of_a_selected_matrix_block_repository(self) -> None:
        jobs = results(False, True, apps=("filament", "printers"))
        self.assertEqual(unexpected(jobs), [])
        for state in ("failure", "cancelled", "skipped"):
            with self.subTest(state=state):
                jobs["app-browser"]["result"] = state
                self.assertEqual(unexpected(jobs), [Unexpected("app-browser", state, "success")])

    def test_missing_matrix_job_cannot_satisfy_repository(self) -> None:
        jobs = results(False, True, apps=("filament",))
        del jobs["app-browser"]
        self.assertEqual(unexpected(jobs), [Unexpected("app-browser", "missing", "success")])

    def test_invalid_browser_selections_fail_instead_of_skipping(self) -> None:
        for raw in (None, "", "{}", '"printers"', '["unknown"]', '["printers",null]', '["filament","filament"]'):
            with self.subTest(raw=raw):
                jobs = results(False, True)
                jobs["changes"]["outputs"]["browser-apps"] = raw
                with self.assertRaises(InvalidChangesError):
                    unexpected(jobs)

    def test_a_missing_change_filter_output_is_not_a_documentation_only_change(self) -> None:
        for outputs in ({"rust": "", "web": "false"}, {"web": "true"}, None):
            with self.subTest(outputs=outputs):
                jobs = results(False, False)
                jobs["changes"]["outputs"] = outputs
                with self.assertRaises(InvalidChangesError):
                    unexpected(jobs)
