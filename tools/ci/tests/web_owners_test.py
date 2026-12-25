"""Exercise owner selection, exact Bun arguments and the LCOV handoff."""

import tempfile
import unittest
from collections.abc import Sequence
from pathlib import Path
from subprocess import CompletedProcess
from unittest.mock import patch
from xml.etree import ElementTree

from tools.ci import web_owners
from tools.process import ToolError

SETTINGS_TEST = "apps/settings/web/src/elements/page/__tests__/page.test.ts"
WORKSHOP_TEST = "host/web/workshop/__tests__/workshop-release.test.ts"
DOCUMENT_TEST = "host/web/release-document.test.ts"
PRODUCTION = "apps/production/web"


class WebOwnersTest(unittest.TestCase):
    def setUp(self) -> None:
        directory = self.enterContext(tempfile.TemporaryDirectory())
        self.root = Path(directory)
        self.coverage = self.root / "coverage with spaces"
        self.report = self.coverage / "lcov.info"
        self.commands: list[tuple[str, ...]] = []
        self.reported_files: Sequence[str] | None = None
        self.executed = 1
        self.fail_test = False
        self.fail_build = False

    def add_file(self, relative: str) -> None:
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.touch()

    def stub_bun(self, command: tuple[str, ...], *, cwd: Path) -> CompletedProcess[str]:
        self.assertEqual(cwd, self.root)
        self.commands.append(command)
        if command[1] == "test":
            junit_flag = command[7]
            self.assertEqual(junit_flag.partition("=")[0], "--reporter-outfile")
            report = Path(junit_flag.partition("=")[2])
            files = tuple(file.removeprefix("./") for file in command[8:])
            suites = ElementTree.Element("testsuites", tests=str(self.executed), skipped="0")
            for file in files if self.reported_files is None else self.reported_files:
                ElementTree.SubElement(suites, "testsuite", file=file)
            ElementTree.ElementTree(suites).write(report)
            if self.fail_test:
                raise ToolError("failed")
            report.with_name("lcov.info").write_text(f"SF:{files[0]}\nDA:1,1\nend_of_record\n", encoding="utf-8")
        elif self.fail_build:
            raise ToolError("build failed")
        return CompletedProcess(command, 0)

    def run_suites(self, *suites: web_owners.Suite) -> None:
        with patch.object(web_owners, "run", side_effect=self.stub_bun):
            web_owners.run_suites(suites, self.coverage, self.root)

    def test_app_owns_only_its_test_files_and_build(self) -> None:
        for path in (
            SETTINGS_TEST,
            "apps/settings/web/check_spec.mts",
            "apps/settings/web/node_modules/nested/other.test.ts",
            "apps/settings/web/dist/copied.test.js",
            "apps/settings-copy/web/pretend/apps/settings/web/collision.test.ts",
            "apps/projects/web/src/elements/page/__tests__/page.test.ts",
        ):
            self.add_file(path)

        self.run_suites(web_owners.OWNERS["settings"])
        self.assertEqual(len(self.commands), 2)
        tests, build = self.commands
        self.assertEqual(
            tests[:5], ("bun", "test", "--preload", "./shared/web/__tests__/setup.ts", "--coverage-reporter=lcov")
        )
        self.assertEqual(tests[8:], ("./apps/settings/web/check_spec.mts", f"./{SETTINGS_TEST}"))
        self.assertEqual(build, ("bun", "run", "--cwd", "apps/settings/web", "build"))
        self.assertTrue(self.report.is_file())

    def test_production_builds_and_supplies_empty_input_until_it_has_tests(self) -> None:
        self.add_file(f"{PRODUCTION}/manifest.json")
        self.run_suites(web_owners.OWNERS["production"])
        build = ("bun", "run", "--cwd", PRODUCTION, "build")
        self.assertEqual(self.commands, [build])
        self.assertEqual(self.report.read_bytes(), b"")

        self.add_file(f"{PRODUCTION}/src/first.test.ts")
        self.run_suites(web_owners.OWNERS["production"])
        self.assertEqual(len(self.commands), 3)
        self.assertEqual(self.commands[1][8:], (f"./{PRODUCTION}/src/first.test.ts",))
        self.assertEqual(self.commands[2], build)
        self.assertNotEqual(self.report.read_bytes(), b"")

    def test_missing_test_scope_or_unexpected_empty_suite_fails_before_build(self) -> None:
        self.add_file("apps/settings/web/manifest.json")
        self.add_file("apps/help/web/manifest.json")
        for owner in ("help", "settings", "production"):
            with self.subTest(owner=owner), self.assertRaises(ToolError):
                self.run_suites(web_owners.OWNERS[owner])
        self.assertEqual(self.commands, [])
        self.assertFalse(self.report.exists())

    def test_successful_exit_without_selected_tests_fails_before_build(self) -> None:
        self.add_file(SETTINGS_TEST)
        for files, executed in (((), 0), ((SETTINGS_TEST,), 0), (("other.test.ts",), 1)):
            with self.subTest(files=files, executed=executed):
                self.commands.clear()
                self.reported_files = files
                self.executed = executed
                with self.assertRaises(ToolError):
                    self.run_suites(web_owners.OWNERS["settings"])
                self.assertEqual(len(self.commands), 1)
                self.assertFalse(self.report.exists())

    def test_build_failure_does_not_publish_coverage(self) -> None:
        self.add_file(SETTINGS_TEST)
        self.fail_build = True
        with self.assertRaises(ToolError):
            self.run_suites(web_owners.OWNERS["settings"])
        self.assertFalse(self.report.exists())

    def test_captain_reads_distinct_release_inputs_before_cleanup_without_changing_coverage(self) -> None:
        self.add_file(WORKSHOP_TEST)
        self.add_file(DOCUMENT_TEST)
        files = {}

        def collect(_framework: str, suite: str, path: Path) -> None:
            files[suite] = [s.get("file") for s in ElementTree.parse(path).iter("testsuite")]

        with (
            patch.object(web_owners, "run", side_effect=self.stub_bun),
            patch.object(web_owners, "report_file", side_effect=collect),
        ):
            web_owners.run_suites(
                (web_owners.RELEASE, web_owners.RELEASE_DOCUMENT), self.coverage, self.root, captain=True
            )
        self.assertEqual(files, {"web-release": [WORKSHOP_TEST], "web-release-document": [DOCUMENT_TEST]})
        with_captain = self.report.read_bytes()
        self.run_suites(web_owners.RELEASE, web_owners.RELEASE_DOCUMENT)
        self.assertEqual(with_captain, self.report.read_bytes())

    def test_failed_bun_only_reports_the_selected_files_and_never_exports_lcov(self) -> None:
        self.add_file(SETTINGS_TEST)
        self.fail_test = True
        for files, valid in [(["other.test.ts"], False), ([SETTINGS_TEST], True)]:
            self.reported_files = files
            with (
                patch.object(web_owners, "run", side_effect=self.stub_bun),
                patch("tools.ci.rwx_results.parse", side_effect=ToolError()) as parse,
                self.assertRaises(ToolError),
            ):
                web_owners.run_suites((web_owners.OWNERS["settings"],), self.coverage, self.root, captain=True)
            self.assertEqual(parse.called, valid)
            self.assertFalse(self.report.exists())

    def test_dtd_is_rejected_before_using_a_bun_report(self) -> None:
        report = self.root / "junit.xml"
        report.write_text(
            f'<!DOCTYPE testsuites [<!ENTITY file "{SETTINGS_TEST}">]>'
            '<testsuites tests="1" skipped="0"><testsuite file="&file;" /></testsuites>'
        )
        with self.assertRaises(ToolError):
            web_owners._verify_test_run((SETTINGS_TEST,), report)

    def test_host_shared_and_release_have_distinct_inputs(self) -> None:
        host = "host/web/src/__tests__/host.test.ts"
        shared = "shared/web/__tests__/shared.test.ts"
        for path in (host, shared, WORKSHOP_TEST, DOCUMENT_TEST, "host/web/__tests__/release-artifacts.test.ts"):
            self.add_file(path)
        self.run_suites(
            web_owners.OWNERS["host"], web_owners.OWNERS["shared"], web_owners.RELEASE, web_owners.RELEASE_DOCUMENT
        )
        self.assertEqual(
            [(command[3], command[8:]) for command in self.commands],
            [
                ("./shared/web/__tests__/setup.ts", (f"./{host}",)),
                ("./shared/web/__tests__/setup.ts", (f"./{shared}",)),
                ("./host/web/workshop/__tests__/setup.ts", (f"./{WORKSHOP_TEST}",)),
                ("./shared/web/__tests__/setup.ts", (f"./{DOCUMENT_TEST}",)),
            ],
        )

    def test_cli_routes_release_suites_to_one_report_directory(self) -> None:
        with patch.object(web_owners, "run_suites", autospec=True) as run_suites:
            self.assertEqual(web_owners.main(["release", str(self.coverage)]), 0)
            run_suites.assert_called_once_with(
                (web_owners.RELEASE, web_owners.RELEASE_DOCUMENT), self.coverage, captain=False
            )
        self.assertEqual(web_owners.main(["run", "other", str(self.coverage)]), 2)
