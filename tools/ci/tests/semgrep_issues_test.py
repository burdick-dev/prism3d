import json
import os
import re
import tempfile
import unittest
from collections.abc import Sequence
from dataclasses import asdict, replace
from pathlib import Path
from subprocess import CompletedProcess
from unittest.mock import patch

from tools.ci.semgrep_issues import Finding, issue_findings, main
from tools.process import ToolError
from tools.workflows import load

SHA = "a" * 40
FIRST = Finding("b" * 128 + "_0", "high", "example.rule", "src/name (test).ts", 5)
SECOND = Finding("c" * 128 + "_0", "critical", "example.other", "src/other.ts", 12)


def semgrep_match(finding: Finding, severity: str, **extra_fields: object) -> dict[str, object]:
    return {
        "check_id": finding.rule,
        "path": finding.path,
        "start": {"line": finding.line},
        "extra": {
            "fingerprint": finding.fingerprint,
            "severity": severity,
            "metadata": {"category": "security"},
            "is_ignored": False,
            "message": "invented source embedded in a rule message",
            "lines": "invented source snippet",
            **extra_fields,
        },
    }


class IssueFindings(unittest.TestCase):
    def test_only_high_and_critical_security_code_findings_are_selected(self) -> None:
        report = {
            "results": [
                semgrep_match(FIRST, "WARNING"),
                semgrep_match(FIRST, "MEDIUM"),
                semgrep_match(FIRST, "ERROR", is_ignored=True),
                semgrep_match(FIRST, "ERROR", metadata={}),
                semgrep_match(FIRST, "ERROR", metadata={"category": "correctness"}),
                semgrep_match(FIRST, "ERROR", sca_info={"reachable": True}),
                semgrep_match(FIRST, "ERROR", secret_hash="hash"),
                semgrep_match(FIRST, "ERROR", validation_state="CONFIRMED_VALID"),
                semgrep_match(FIRST, "ERROR"),
                semgrep_match(FIRST, "HIGH"),
                semgrep_match(SECOND, "CRITICAL"),
            ]
        }
        self.assertEqual(issue_findings(report), [FIRST, SECOND])

    def test_an_unusable_identity_or_source_location_refuses_the_report(self) -> None:
        match = semgrep_match(FIRST, "HIGH")
        bad_matches = [
            semgrep_match(FIRST, "HIGH", fingerprint="requires login"),
            {**match, "path": "../outside"},
            {**match, "path": "src/control\n.ts"},
            {**match, "start": {"line": True}},
        ]
        for bad in bad_matches:
            with self.subTest(bad=bad), self.assertRaises(ToolError):
                issue_findings({"results": [bad]})


class SemgrepIssues(unittest.TestCase):
    def setUp(self) -> None:
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.report = Path(temporary.name) / "semgrep-issues.json"
        self.outputs = Path(temporary.name) / "outputs"
        self.env = {
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_REPOSITORY": "owner/repo",
            "GITHUB_SHA": SHA,
            "GITHUB_RUN_ID": "1234",
            "GITHUB_OUTPUT": str(self.outputs),
            "GH_TOKEN": "fake-token",
        }

    def command(self, command: str, **env: str) -> int:
        with patch.dict(os.environ, self.env | env, clear=True):
            return main([command, str(self.report)])

    def scan_result(self, status: int, results: list[dict[str, object]]) -> int:
        def stand_in(args: Sequence[str | Path], *, check: bool) -> CompletedProcess[str]:
            self.assertEqual(args[:-1], ["semgrep", "ci", "--no-suppress-errors", "--json-output"])
            self.assertFalse(check)
            Path(args[-1]).write_text(json.dumps({"results": results, "errors": []}), encoding="utf-8")
            return CompletedProcess(args, status)

        with patch("tools.ci.semgrep_issues.run", side_effect=stand_in):
            return self.command("scan")

    def test_only_main_pushes_schedules_and_manual_runs_can_write(self) -> None:
        for event, ref in (
            ("pull_request", "refs/pull/2/merge"),
            ("pull_request", "refs/heads/main"),
            ("workflow_dispatch", "refs/heads/feature"),
            ("push", "refs/tags/main"),
            ("workflow_run", "refs/heads/main"),
        ):
            with (
                self.subTest(event=event, ref=ref),
                patch("tools.ci.semgrep_issues.run") as run,
                patch("tools.ci.semgrep_issues.output") as output,
            ):
                self.assertEqual(self.command("scan", GITHUB_EVENT_NAME=event, GITHUB_REF=ref), 1)
                self.assertEqual(self.command("publish", GITHUB_EVENT_NAME=event, GITHUB_REF=ref), 1)
                run.assert_not_called()
                output.assert_not_called()

    def test_main_scan_keeps_blocking_status_and_emits_only_issue_metadata(self) -> None:
        self.assertEqual(self.scan_result(1, [semgrep_match(FIRST, "ERROR")]), 1)
        self.assertEqual(self.outputs.read_text(encoding="utf-8").splitlines(), ["report=true"])
        self.assertEqual(json.loads(self.report.read_text(encoding="utf-8")), [asdict(FIRST)])

    def test_no_report_is_published_for_empty_or_failed_scans(self) -> None:
        for status, matches in ((0, []), (2, [semgrep_match(FIRST, "ERROR")])):
            with self.subTest(status=status):
                self.assertEqual(self.scan_result(status, matches), status)
                self.assertFalse(self.outputs.exists())
                self.assertFalse(self.report.exists())

    def test_paginated_closed_issues_prevent_duplicates_after_line_changes(self) -> None:
        self.report.write_text(json.dumps([asdict(FIRST), asdict(SECOND), asdict(SECOND)]), encoding="utf-8")
        previous_body = replace(FIRST, line=8).issue("owner/repo", "b" * 40, "11")["body"]
        pages = (
            json.dumps([[{"body": None}], [{"state": "closed", "body": previous_body}]]),
            json.dumps([[{"name": "semgrep"}]]),
        )
        with (
            patch("tools.ci.semgrep_issues.output", side_effect=pages) as output,
            patch("tools.ci.semgrep_issues.run") as run,
        ):
            self.assertEqual(self.command("publish", GITHUB_EVENT_NAME="schedule"), 0)
        self.assertEqual(
            output.call_args_list[0].args[0],
            [
                "gh",
                "api",
                "repos/owner/repo/issues",
                "--method",
                "GET",
                "--paginate",
                "--slurp",
                "-f",
                "state=all",
                "-f",
                "labels=semgrep",
                "-f",
                "per_page=100",
            ],
        )
        self.assertEqual(len(run.call_args_list), 2)
        label_call, issue_call = run.call_args_list
        self.assertEqual(label_call.args[0][2], "repos/owner/repo/labels")
        self.assertEqual(
            json.loads(label_call.kwargs["stdin"]),
            {
                "name": "semgrep-critical",
                "color": "b60205",
                "description": "Critical-severity Semgrep Code finding",
            },
        )
        self.assertEqual(issue_call.args[0][2], "repos/owner/repo/issues")
        issue = json.loads(issue_call.kwargs["stdin"])
        self.assertEqual(issue["labels"], ["semgrep", "semgrep-critical"])
        self.assertEqual(
            re.findall(r"\]\((https://[^)]+)\)", issue["body"]),
            [
                "https://semgrep.dev/r/example.other",
                f"https://github.com/owner/repo/blob/{SHA}/src/other.ts#L12",
                "https://github.com/owner/repo/actions/runs/1234",
            ],
        )

    def test_manual_main_scan_can_publish_and_reruns_skip_recorded_issue(self) -> None:
        self.report.write_text(json.dumps([asdict(FIRST)]), encoding="utf-8")
        with (
            patch("tools.ci.semgrep_issues.output", return_value="[]"),
            patch("tools.ci.semgrep_issues.run") as run,
        ):
            self.assertEqual(self.command("publish", GITHUB_EVENT_NAME="workflow_dispatch"), 0)
        label, severity, issue = (json.loads(call.kwargs["stdin"]) for call in run.call_args_list)
        self.assertEqual((label["name"], severity["name"]), ("semgrep", "semgrep-high"))
        self.assertEqual(issue["labels"], ["semgrep", "semgrep-high"])
        self.assertEqual(
            re.findall(r"\]\((https://github\.com/[^)]+/blob/[^)]+)\)", issue["body"]),
            [f"https://github.com/owner/repo/blob/{SHA}/src/name%20%28test%29.ts#L5"],
        )
        with (
            patch("tools.ci.semgrep_issues.output", return_value=json.dumps([[issue]])),
            patch("tools.ci.semgrep_issues.run") as run,
        ):
            self.assertEqual(self.command("publish"), 0)
            run.assert_not_called()

    def test_lookup_failure_never_creates_issues(self) -> None:
        self.report.write_text(json.dumps([asdict(FIRST)]), encoding="utf-8")
        with (
            patch("tools.ci.semgrep_issues.output", side_effect=ToolError("GitHub unavailable")),
            patch("tools.ci.semgrep_issues.run") as run,
        ):
            self.assertEqual(self.command("publish"), 1)
            run.assert_not_called()

    def test_missing_issue_token_does_not_fall_back_to_another_credential(self) -> None:
        self.report.write_text(json.dumps([asdict(FIRST)]), encoding="utf-8")
        with (
            patch("tools.ci.semgrep_issues.output") as output,
            patch("tools.ci.semgrep_issues.run") as run,
        ):
            self.assertEqual(self.command("publish", GH_TOKEN=""), 1)
            output.assert_not_called()
            run.assert_not_called()

    def test_the_issue_token_is_isolated_from_the_scanner(self) -> None:
        jobs = load(".github/workflows/semgrep.yml")["jobs"]
        writer = jobs["publish-issues"]
        self.assertNotIn("issues", jobs["semgrep"]["permissions"])
        self.assertEqual(writer["permissions"], {"contents": "read", "issues": "write"})
        self.assertEqual(writer["needs"], "semgrep")
        self.assertIs(writer["concurrency"]["cancel-in-progress"], False)
