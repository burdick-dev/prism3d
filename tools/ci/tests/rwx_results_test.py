"""Test completed-run reporting without a Captain account, a browser or external fixtures."""

import json
import os
import tempfile
import unittest
from pathlib import Path
from subprocess import CompletedProcess
from unittest.mock import patch

from tools.ci import rust_owners, rwx_results
from tools.ci.rust_results import rust_results
from tools.ci.rwx_results import Document, InvalidResultsError, case, identities, parse
from tools.process import ROOT, ToolError

HEADER = "     Running tests/run.rs (target/debug/deps/run-123)"
PASSED = ["test unit::reads ... ok", "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out"]
BINARIES = {"run-123": "sample/test:run"}


class CargoResults(unittest.TestCase):
    def test_preserves_names_and_outcomes_without_leaking_hashes_output_or_inventing_timings(self) -> None:
        lines = [
            HEADER,
            "test unit::rejects - should panic ... ok",
            "test ignored ... ignored, private reason",
            "test bad ... FAILED",
            "failures:",
            "test private ... ok",
            "test result: FAILED. 1 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out",
        ]
        report = rust_results("rust-sample-sqlite", BINARIES, lines, success=False)
        self.assertEqual(
            [(t["name"], t["attempt"]) for t in report["tests"]],
            [
                (
                    "rust-sample-sqlite sample/test:run unit::rejects",
                    {"status": {"kind": "successful"}, "durationInNanoseconds": None},
                ),
                (
                    "rust-sample-sqlite sample/test:run ignored",
                    {"status": {"kind": "skipped"}, "durationInNanoseconds": None},
                ),
                (
                    "rust-sample-sqlite sample/test:run bad",
                    {"status": {"kind": "failed"}, "durationInNanoseconds": None},
                ),
            ],
        )

    def test_missing_incomplete_or_mismatched_binaries_cannot_publish_a_green_run(self) -> None:
        for lines in ([], [HEADER], [HEADER, PASSED[1]]):
            with self.subTest(lines=lines), self.assertRaises(InvalidResultsError):
                rust_results("sample", BINARIES, lines, success=True)

    def test_two_binaries_can_use_the_same_name_but_a_repeat_in_one_is_ambiguous(self) -> None:
        lines = [HEADER, *PASSED, "     Running unittests src/lib.rs (target/debug/deps/lib-abc)", *PASSED]
        report = rust_results("sample", {**BINARIES, "lib-abc": "sample/lib:sample"}, lines, success=True)
        self.assertEqual(len(identities(report)), 2)
        with self.assertRaises(InvalidResultsError):
            identities({"tests": report["tests"] * 2})

    def test_peer_engine_reports_remain_separate_even_if_captain_is_unavailable(self) -> None:
        reports = {}

        def upload(suite: str, path: Path) -> Document:
            reports[suite] = json.loads(path.read_text())["tests"][0]["name"]
            raise ToolError("unavailable")

        with (
            patch.object(rust_owners, "job_postgres"),
            patch.object(rust_owners, "tee", return_value=(0, [HEADER, *PASSED])),
            patch.object(rwx_results, "publish", side_effect=upload),
        ):
            rust_owners.run_tests("filament-machines", ["cargo", "test"], {}, labels=BINARIES)
        self.assertEqual(
            reports,
            {
                "prism3d-rust-filament-machines-postgres": (
                    "rust-filament-machines-postgres sample/test:run unit::reads"
                ),
                "prism3d-rust-filament-machines-sqlite": "rust-filament-machines-sqlite sample/test:run unit::reads",
            },
        )

    def test_failed_cargo_still_fails_when_there_is_no_report(self) -> None:
        with patch.object(rust_owners, "tee", return_value=(101, [])), self.assertRaises(ToolError):
            rust_owners.report_pass("rust-sample-default", ["cargo", "test"], {}, BINARIES)


def raw_case(name: str) -> Document:
    return {
        "name": name,
        "location": {"file": "sample.ts", "line": 1},
        "attempt": {
            "durationInNanoseconds": 200,
            "status": {"kind": "failed", "message": "private"},
            "stdout": "private",
            "meta": {"project": "owner", "fileAttachments": ["private"]},
        },
    }


class FrameworkResults(unittest.TestCase):
    def test_keeps_project_but_no_session_data_attachments_failure_output_or_original_file(self) -> None:
        raw = {"tests": [raw_case("opens")], "summary": {"tests": 1}, "derivedFrom": ["private"]}
        with patch.object(rwx_results, "output", return_value=json.dumps(raw)):
            document = parse("Playwright", Path("test.json"))
        self.assertEqual(identities(document), {("owner", "sample.ts", "opens")})
        self.assertEqual(document["tests"][0]["attempt"]["durationInNanoseconds"], 200)
        self.assertEqual(document["tests"][0]["attempt"]["meta"], {"project": "owner"})
        self.assertNotIn("private", json.dumps(document))

    def test_python_failure_name_does_not_expose_subtest_arguments(self) -> None:
        test = case("unittest", raw_case("tools.Example.test_import [private] (row='private')"))
        self.assertEqual(test["name"], "tools.Example.test_import")

    def test_repeated_bun_table_titles_keep_both_rows(self) -> None:
        raw = {"tests": [raw_case("reads %s")] * 2, "summary": {"tests": 2}}
        with patch.object(rwx_results, "output", return_value=json.dumps(raw)):
            result = parse("Bun", Path("junit.xml"))
        self.assertEqual([test["name"] for test in result["tests"]], ["reads %s", "reads %s [row 2]"])

    def test_bad_reports_are_isolated_and_the_next_valid_run_can_publish(self) -> None:
        with (
            patch.object(rwx_results, "output", side_effect=[ToolError(), "{", "null", '{"tests":[]}']),
            patch.object(rwx_results, "publish") as publish,
        ):
            for _ in range(4):
                rwx_results.report_file("Bun", "web-release", Path("junit.xml"))
            publish.assert_not_called()
            valid = rust_results("sample", BINARIES, [HEADER, *PASSED], success=True)
            publish.return_value = {**valid, "summary": {"tests": 1}}
            rwx_results.report("sample", lambda: valid)
            self.assertEqual(publish.call_args.args[0], "prism3d-sample")

    def test_repeated_upload_cannot_overwrite_the_original_task_result(self) -> None:
        directory = self.enterContext(tempfile.TemporaryDirectory())
        existing = Path(directory) / "sample.json"
        existing.write_text("{}")
        with (
            patch.dict(os.environ, RWX_TASK_ID="example", RWX_TEST_RESULTS=directory),
            patch.object(rwx_results, "run") as runner,
            self.assertRaises(InvalidResultsError),
        ):
            rwx_results.publish("sample", Path("results.json"))
        runner.assert_not_called()

    def test_nonzero_captain_with_a_result_still_reads_the_file_and_leaves_a_task_warning(self) -> None:
        directory = Path(self.enterContext(tempfile.TemporaryDirectory()))
        report = directory / "prism3d-web-settings.json"
        env = {
            "RWX_TASK_ID": "example",
            "RWX_TEST_RESULTS": str(directory),
            "RWX_WARNINGS": str(directory),
            "REPORT_SHA": "a" * 40,
            "REPORT_SUBJECT": "Example",
            "REPORT_BRANCH": "ci/example",
        }

        def captain(command: list[str], *, cwd: Path, env: dict[str, str], check: bool) -> CompletedProcess[str]:
            self.assertFalse(check)
            self.assertEqual(env["RWX_GIT_REPOSITORY_NAME"], "prism3d-app/prism3d")
            self.assertEqual(env["RWX_GIT_REF"], "refs/heads/ci/example")
            self.assertEqual(env["RWX_GIT_COMMIT_SHA"], "a" * 40)
            self.assertEqual(cwd, directory)
            report.write_text('{"summary":{"tests":1,"failed":1}}')
            return CompletedProcess(command, 1)

        with patch.dict(os.environ, env, clear=True), patch.object(rwx_results, "run", side_effect=captain):
            parsed = rwx_results.publish("prism3d-web-settings", directory / "results.json")
            self.assertEqual(parsed["summary"]["failed"], 1)
            self.assertTrue((directory / "captain-prism3d-web-settings").is_file())

    def test_local_parse_never_attempts_an_upload(self) -> None:
        with (
            patch.dict(os.environ, {}, clear=True),
            patch.object(rwx_results, "output", return_value='{"summary":{"tests":3}}'),
            patch.object(rwx_results, "run") as uploader,
        ):
            parsed = rwx_results.publish("sample", Path("results.json"))
            self.assertEqual(parsed["summary"]["tests"], 3)
            uploader.assert_not_called()

    def test_two_engine_reports_keep_both_captain_links_in_the_same_task(self) -> None:
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        env = {"RWX_TASK_ID": "task", "RWX_TEST_RESULTS": str(root), "RWX_LINKS": str(root)}

        def captain(command: list[str], *, cwd: Path, env: dict[str, str], check: bool) -> CompletedProcess[str]:
            suite = command[2]
            self.assertFalse(check)
            report = json.loads((cwd / "results.json").read_text())
            report["summary"] = {"tests": 1}
            (root / f"{suite}.json").write_text(json.dumps(report))
            (Path(env["RWX_LINKS"]) / "View Captain results").write_text(f"https://example.org/{suite}")
            return CompletedProcess(command, 0)

        with (
            patch.dict(os.environ, env, clear=True),
            patch.object(rwx_results, "captain_env", return_value=env),
            patch.object(rwx_results, "run", side_effect=captain),
        ):
            for engine in ("sqlite", "postgres"):
                rwx_results.report(engine, lambda: rust_results("sample", BINARIES, [HEADER, *PASSED], success=True))
        self.assertEqual(
            {link.name: link.read_text() for link in root.glob("Captain *")},
            {
                "Captain prism3d-sqlite": "https://example.org/prism3d-sqlite",
                "Captain prism3d-postgres": "https://example.org/prism3d-postgres",
            },
        )

    def test_unittest_discovery_retains_the_pattern_and_the_runner_exit_code(self) -> None:
        args = ["discover", "-s", "tools", "-t", ".", "-p", "*_test.py"]
        command = ["python3", "-B", "-m", "unittest", *args]
        with (
            patch.object(rwx_results, "run", return_value=CompletedProcess(command, 1)) as runner,
            patch.object(rwx_results, "report_file") as reporter,
        ):
            self.assertEqual(rwx_results.main(["unittest", "unittest-discover", *command]), 1)
            self.assertEqual(runner.call_args.args[0][7:], [*args, "--output-file", str(reporter.call_args.args[2])])

    def test_playwright_failure_preserves_the_command_status_and_cleans_its_report(self) -> None:
        command = ["bunx", "playwright", "test", "-c", "apps.config.ts"]
        with (
            patch.object(rwx_results, "run", return_value=CompletedProcess(command, 7)) as runner,
            patch.object(rwx_results, "output", side_effect=ToolError()),
        ):
            self.assertEqual(rwx_results.main(["Playwright", "browser-settings-apps", *command]), 7)
            self.assertEqual(runner.call_args.args[0], [*command, "--reporter=line,json"])
            self.assertEqual(runner.call_args.kwargs["cwd"], ROOT / "e2e")
            self.assertFalse(Path(runner.call_args.kwargs["env"]["PLAYWRIGHT_JSON_OUTPUT_NAME"]).parent.exists())
