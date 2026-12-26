import json
import unittest
from collections.abc import Mapping, Sequence
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.coverage.codecov import read_settings
from tools.ci.coverage.file_floors import changed_sources
from tools.ci.coverage.owners import Owner, read_owners
from tools.ci.coverage.reports import publish_inputs, send_to_repowise, validated, web_inputs
from tools.ci.coverage.web_lcov import Record, parse_lcov
from tools.process import ToolError, output
from tools.repowise import Reply

RUST = Owner("filament-service", ("apps/filament/service/",))
WEB = Owner("filament-web", ("apps/filament/web/src/",))
SHARED_WEB = Owner("shared-web", ("shared/web/src/",))


def lcov(source: str, hits: int = 1) -> str:
    return f"SF:{source}\nDA:1,{hits}\nend_of_record\n"


class Reports(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.reports = self.root / "reports"
        self.reports.mkdir()
        self.rust = self.reports / "filament-service.lcov"
        self.web = self.reports / "filament-web.lcov"
        self.env = {
            "GITHUB_REPOSITORY": "example/workshop",
            "HEAD_SHA": "a" * 40,
            "PR_NUMBER": "7",
            "GITHUB_EVENT_NAME": "pull_request",
            "RUN_URL": "https://example.test/run/1",
            "GITHUB_WORKSPACE": "/work",
            "REPORTS_DIR": str(self.reports),
            "COVERAGE_OWNERS": '["filament-service","filament-web"]',
        }
        self.rust.write_text(lcov("apps/filament/service/src/entry.rs"))

    def test_selected_reports_are_not_inferred_from_the_files_that_exist(self) -> None:
        with self.assertRaises(ToolError):
            validated(self.reports, [])
        with self.assertRaises(ToolError):
            validated(self.reports, [RUST, WEB])
        self.web.write_text(lcov("apps/filament/web/src/view.ts"))
        with self.assertRaises(ToolError):
            validated(self.reports, [RUST])
        self.assertEqual(set(validated(self.reports, [RUST, WEB])), {RUST, WEB})

    def test_owner_file_must_be_nonempty_terminated_and_correctly_attributed(self) -> None:
        path = "apps/filament/web/src/view.ts"
        for report in (
            "",
            f"SF:{path}\nend_of_record\n",
            f"SF:{path}\nDA:1,1\n",
            f"SF:{path}\nDA:1,error\nend_of_record\n",
            lcov(path) + lcov("apps/settings/web/src/view.ts"),
            lcov(path) * 2,
            lcov("apps/filament/web/src/../view.ts"),
            lcov("/work/" + path),
        ):
            with self.subTest(report=report), self.assertRaises(ToolError):
                self.web.write_text(report)
                validated(self.reports, [RUST, WEB])

    def test_only_a_validated_selection_is_output_to_the_action(self) -> None:
        output = self.root / "output"
        env = {**self.env, "GITHUB_OUTPUT": str(output)}
        with self.assertRaises(ToolError):
            publish_inputs("validate", env)
        self.assertFalse(output.exists())
        self.web.write_text(lcov("apps/filament/web/src/view.ts"))
        publish_inputs("validate", env)
        self.assertEqual(json.loads(output.read_text().partition("=")[2]), [RUST.flag, WEB.flag])

    def test_main_cannot_publish_a_partial_set(self) -> None:
        self.web.write_text(lcov("apps/filament/web/src/view.ts"))
        with self.assertRaises(ToolError):
            publish_inputs("validate", {**self.env, "GITHUB_EVENT_NAME": "push"})

    def test_a_missing_report_prevents_repowise_upload(self) -> None:
        with patch("tools.ci.coverage.reports.post_coverage") as post, self.assertRaises(ToolError):
            publish_inputs("repowise", self.env)
        post.assert_not_called()

    def test_pr_web_artifacts_have_an_exact_set_of_inputs(self) -> None:
        root = self.root / "web-inputs"
        for name in ("release", WEB.flag):
            report = root / name / "lcov.info"
            report.parent.mkdir(parents=True)
            report.write_text("")
        expected = {name: root / name / "lcov.info" for name in ("release", WEB.flag)}
        self.assertEqual(web_inputs(root, [RUST, WEB]), expected)
        with self.assertRaises(ToolError):
            web_inputs(root, [RUST, WEB, SHARED_WEB])
        with self.assertRaises(ToolError):
            web_inputs(root, [RUST])
        (root / WEB.flag / "extra.info").write_text("")
        with self.assertRaises(ToolError):
            web_inputs(root, [WEB])

    def test_repowise_receives_one_lcov_per_language_with_the_expected_run_metadata(self) -> None:
        self.web.write_text(lcov("apps/filament/web/src/view.ts"))
        shared = self.reports / "shared-web.lcov"
        shared.write_text(lcov("shared/web/src/runtime.ts", 0))
        reports = validated(self.reports, [RUST, WEB, SHARED_WEB])
        observed: dict[str, list[Record]] = {}

        def post(fields: Mapping[str, str], files: Sequence[tuple[str, Path]], bearer: str | None) -> Reply:
            self.assertEqual(
                dict(fields),
                {
                    "repository": "example/workshop",
                    "head_sha": "a" * 40,
                    "pr_number": "7",
                    "event": "pull_request",
                    "run_url": "https://example.test/run/1",
                    "workspace": "/work",
                },
            )
            self.assertEqual([field for field, _ in files], ["report", "report"])
            self.assertEqual(bearer, "fixture-token")
            observed.update((path.parent.name, parse_lcov(path.read_text())) for _, path in files)
            return Reply(202, "{}")

        self.assertTrue(send_to_repowise(reports, self.env, lambda: "fixture-token", post))
        self.assertEqual(observed["rust"], [Record("apps/filament/service/src/entry.rs", ((1, 1),))])
        self.assertEqual(
            observed["web"],
            [Record("apps/filament/web/src/view.ts", ((1, 1),)), Record("shared/web/src/runtime.ts", ((1, 0),))],
        )

    def test_a_refused_or_unanswered_repowise_upload_is_reported_as_not_taken(self) -> None:
        reports = validated(self.reports, [RUST])
        for reply in (Reply(502, "bad gateway"), Reply(None, "")):
            with (
                self.subTest(reply=reply),
                patch("tools.ci.coverage.reports.post_coverage", return_value=reply) as post,
            ):
                self.assertFalse(send_to_repowise(reports, self.env, lambda: None, post))


class CoverageOwners(unittest.TestCase):
    def test_existing_ownership_keeps_service_and_web_evidence_separate(self) -> None:
        owners = read_owners()
        expected = {
            "crates/prism3d/src/server.rs": "host-service",
            "crates/observations-bench/src/main.rs": "shared-service",
            "observations/service/src/store/mod.rs": "shared-service",
            "storage/service/src/lib.rs": "storage-service",
            "apps/help/web/src/elements/page/page.ts": "help-web",
            "apps/production/service/src/lib.rs": "production-service",
            "apps/production/web/src/index.ts": "production-web",
            "apps/settings/web/src/settings.ts": "settings-web",
            "apps/printers/web/src/options/edit.ts": "printers-web",
            "apps/printers/service/src/printers/mod.rs": "printers-service",
        }
        for path, flag in expected.items():
            self.assertEqual([owner.flag for owner in owners.values() if owner.owns(path)], [flag])
        self.assertFalse(any(owner.owns("web/src/workshop-release.ts") for owner in owners.values()))
        self.assertFalse(any(owner.owns("observations/service/tests/history.rs") for owner in owners.values()))
        self.assertNotIn("help-service", owners)
        self.assertNotIn("settings-service", owners)
        self.assertNotIn("observations-service", owners)

    def test_every_tracked_source_subject_to_file_floors_has_exactly_one_owner(self) -> None:
        tracked = output(["git", "ls-files", "-z"]).split("\0")
        pretend_added = "".join(f"A\0{path}\0" for path in tracked if path)
        changes = changed_sources(pretend_added, read_settings().ignore)
        owners = read_owners().values()
        self.assertTrue(changes)
        unattributed = [change.path for change in changes if sum(owner.owns(change.path) for owner in owners) != 1]
        self.assertEqual(unattributed, [])
