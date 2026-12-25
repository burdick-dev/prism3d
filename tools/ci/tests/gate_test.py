import tempfile
import unittest
from pathlib import Path
from typing import Any

from tools.ci.changes import FULL, Selection, select
from tools.ci.gate import InvalidChangesError, Unexpected, receipts, selection, unexpected

ALWAYS = {"changes"}
SERVICE = {"rust-lint", "service", "rust-report"}
WEB = {"web-build", "web-release"}
JOBS = ALWAYS | SERVICE | WEB | {"app-browser", "images", "e2e", "coverage", "scripts", "lint", "package"}


def results(plan: Selection, success: set[str]) -> dict[str, Any]:
    """Represent job outcomes independently of the gate's skip rule."""
    jobs: dict[str, Any] = {name: {"result": "success" if name in success else "skipped"} for name in JOBS}
    jobs["changes"]["outputs"] = plan.outputs()
    return jobs


class Gate(unittest.TestCase):
    def test_the_plan_to_gate_path_allows_only_intended_skips(self) -> None:
        for paths, selected in (
            (["docs/development/ci.md"], set()),
            ([".github/actions/setup-rust-coverage/action.yml"], SERVICE | {"scripts", "lint", "coverage"}),
            (["tools/ci/web_owners.py"], WEB | {"scripts", "lint", "coverage"}),
            (["tools/ci/coverage/reports.py"], SERVICE | WEB | {"scripts", "lint", "coverage"}),
            (["tools/e2e/sandbox.py"], {"scripts", "images", "e2e"}),
            (["e2e/printers-owner.browser.ts"], {"scripts", "lint", "images", "e2e"}),
            (["tools/e2e/tests/sandbox_test.py"], {"scripts"}),
            (["apps/settings/web/src/page.ts"], WEB | {"scripts", "lint", "app-browser", "images", "e2e", "coverage"}),
            (
                ["apps/printers/service/src/printers/mod.rs"],
                SERVICE | {"scripts", "lint", "app-browser", "images", "e2e", "coverage"},
            ),
            (["apps/printers/service/tests/preferences.rs"], SERVICE | {"scripts", "coverage"}),
            (["e2e/apps/printers/fleet.browser.ts"], {"app-browser", "scripts", "lint"}),
            (["storage/service/src/registry.rs"], SERVICE | {"scripts", "lint", "images", "e2e", "coverage"}),
            (
                ["crates/contracts/src/machines/usage_v1.rs"],
                SERVICE | WEB | {"scripts", "lint", "app-browser", "images", "e2e", "coverage"},
            ),
            (
                ["shared/web/src/runtime/index.ts"],
                WEB | {"scripts", "lint", "app-browser", "images", "e2e", "coverage"},
            ),
            (["deploy/compose/filament.settings.yaml"], {"package"}),
        ):
            with self.subTest(paths=paths):
                plan = select(paths, {})
                jobs = results(plan, ALWAYS | selected)
                self.assertEqual(unexpected(jobs, selection(jobs)), [])
                for job in sorted(JOBS - ALWAYS - selected):
                    jobs[job]["result"] = "success"
                    self.assertEqual(unexpected(jobs, selection(jobs)), [Unexpected(job, "success", "skipped")])
                    jobs[job]["result"] = "skipped"

    def test_any_required_job_failure_cancellation_or_unexpected_skip_blocks_the_gate(self) -> None:
        for state in ("failure", "cancelled", "skipped"):
            for name in sorted(JOBS):
                with self.subTest(state=state, job=name):
                    jobs = results(FULL, JOBS)
                    jobs[name]["result"] = state
                    self.assertEqual(unexpected(jobs, selection(jobs)), [Unexpected(name, state, "success")])

    def test_missing_jobs_block_the_gate_even_when_expected_to_skip(self) -> None:
        for job in sorted(JOBS - {"changes"}):
            with self.subTest(job=job):
                jobs = results(Selection(), ALWAYS)
                del jobs[job]
                expected = "success" if job in ALWAYS else "skipped"
                self.assertEqual(unexpected(jobs, selection(jobs)), [Unexpected(job, "missing", expected)])

    def test_new_workflow_jobs_are_required_until_the_gate_explicitly_allows_a_skip(self) -> None:
        jobs = results(FULL, JOBS)
        jobs["new-job"] = {"result": "skipped"}
        self.assertEqual(unexpected(jobs, selection(jobs)), [Unexpected("new-job", "skipped", "success")])

    def test_invalid_selections_fail_instead_of_skipping(self) -> None:
        for key, raw in (
            ("browser-apps", None),
            ("browser-apps", '["printers","printers"]'),
            ("web-owners", '["storage"]'),
            ("web-owners", "{}"),
            ("service-owners", '["settings"]'),
            ("service-owners", '"printers"'),
            ("service-owners", '["printers",null]'),
            ("coverage-owners", '["printers-service"]'),
            ("composed-backends", '["sqlite"]'),
            ("composed-backends", '["postgres"]'),
            ("standalone-owners", '["settings"]'),
            ("e2e-suites", '["printers-postgres"]'),
            ("image-groups", '["unknown"]'),
            ("rust-lanes", '["prism3d"]'),
            ("rust-integration", '["printers"]'),
            ("checks", '["all"]'),
            ("tool-jobs", '["package"]'),
        ):
            with self.subTest(key=key, raw=raw):
                jobs = results(Selection(), ALWAYS)
                jobs["changes"]["outputs"][key] = raw
                with self.assertRaises(InvalidChangesError):
                    selection(jobs)

    def test_coverage_cannot_omit_a_selected_owner_even_if_the_coverage_job_passes(self) -> None:
        jobs = results(FULL, JOBS)
        jobs["changes"]["outputs"]["coverage-owners"] = "[]"
        with self.assertRaises(InvalidChangesError):
            selection(jobs)

    def test_a_green_matrix_is_not_evidence_for_a_missing_owner_or_wrong_backend(self) -> None:
        plan = select(["crates/contracts/src/machines/usage_v1.rs"], {})
        jobs = results(plan, JOBS)
        jobs["changes"]["outputs"]["image-groups"] = '["workshop"]'
        with self.assertRaises(InvalidChangesError):
            selection(jobs)
        jobs = results(plan, JOBS)
        jobs["changes"]["outputs"]["e2e-suites"] = '["printers-sqlite","composed-postgres"]'
        with self.assertRaises(InvalidChangesError):
            selection(jobs)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "browser-filament").write_text("tested-merge\n")
            (root / "browser-printers").write_text("stale-sha\n")
            (root / "printers-sqlite").write_text("tested-merge\n")
            (root / "filament-postgres").write_text("tested-merge\n")
            (root / "composed-mixed").write_text("tested-merge\n")
            self.assertCountEqual(
                receipts(plan, root, "tested-merge"),
                [
                    Unexpected("filament-sqlite", "missing", "receipt"),
                    Unexpected("printers-postgres", "missing", "receipt"),
                    Unexpected("composed-postgres", "missing", "receipt"),
                    Unexpected("composed-sqlite", "missing", "receipt"),
                    Unexpected("screenshots", "missing", "receipt"),
                    Unexpected("composed-mixed", "unexpected", "no receipt"),
                    Unexpected("browser-printers", "invalid", "receipt for tested merge"),
                ],
            )
            (root / "composed-mixed").rename(root / "composed-postgres")
            (root / "composed-sqlite").write_text("tested-merge\n")
            (root / "screenshots").write_text("tested-merge\n")
            (root / "browser-printers").write_text("tested-merge\n")
            (root / "filament-sqlite").write_text("tested-merge\n")
            (root / "printers-postgres").write_text("stale\n")
            self.assertEqual(
                receipts(plan, root, "tested-merge"),
                [Unexpected("printers-postgres", "invalid", "receipt for tested merge")],
            )
            (root / "printers-postgres").write_text("tested-merge\n")
            self.assertEqual(receipts(plan, root, "tested-merge"), [])
