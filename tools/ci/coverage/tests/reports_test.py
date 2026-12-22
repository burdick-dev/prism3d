import unittest
from collections.abc import Mapping, Sequence
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.coverage.reports import NoneSelected, WithoutLineData, problems, selected, send_to_repowise
from tools.repowise import Reply

REPORT = "SF:source\nDA:1,1\nend_of_record\n"


Sent = tuple[Mapping[str, str], list[Path], str | None]


class Reports(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.rust = Path(directory.name) / "rust.info"
        self.web = Path(directory.name) / "web.info"
        self.env = {
            "RUST_REPORT": str(self.rust),
            "WEB_REPORT": str(self.web),
            "GITHUB_REPOSITORY": "example/workshop",
            "HEAD_SHA": "a" * 40,
            "PR_NUMBER": "7",
            "GITHUB_EVENT_NAME": "pull_request",
            "RUN_URL": "https://example.test/run/1",
            "GITHUB_WORKSPACE": "/work",
        }

    def test_a_run_that_selected_no_report_is_refused(self) -> None:
        self.assertEqual(problems(selected({"RUST_REPORT": "", "WEB_REPORT": ""})), [NoneSelected()])

    def test_one_selected_report_with_line_data_is_enough(self) -> None:
        self.rust.write_text(REPORT)
        self.assertEqual(problems(selected({"RUST_REPORT": str(self.rust), "WEB_REPORT": ""})), [])

    def test_a_missing_or_empty_second_report_is_refused_before_the_first_is_uploaded(self) -> None:
        self.rust.write_text(REPORT)
        self.assertEqual(problems(selected(self.env)), [WithoutLineData(self.web)])
        self.web.write_text("")
        self.assertEqual(problems(selected(self.env)), [WithoutLineData(self.web)])
        self.web.write_text("SF:source\nend_of_record\n")
        self.assertEqual(problems(selected(self.env)), [WithoutLineData(self.web)])
        self.web.write_text(REPORT)
        self.assertEqual(problems(selected(self.env)), [])

    def run_upload(self, reply: Reply, token: str | None) -> tuple[bool, list[Sent]]:
        sent: list[Sent] = []

        def post(fields: Mapping[str, str], files: Sequence[tuple[str, Path]], bearer: str | None) -> Reply:
            sent.append((fields, [path for _, path in files], bearer))
            return reply

        return send_to_repowise(self.env, lambda: token, post), sent

    def test_the_reports_that_exist_are_sent_with_the_run_they_came_from(self) -> None:
        self.rust.write_text(REPORT)
        taken, sent = self.run_upload(Reply(200, "{}"), "fixture-token")
        self.assertTrue(taken)
        expected = {
            "repository": "example/workshop",
            "head_sha": "a" * 40,
            "pr_number": "7",
            "event": "pull_request",
            "run_url": "https://example.test/run/1",
            "workspace": "/work",
        }
        self.assertEqual(sent, [(expected, [self.rust], "fixture-token")])

    def test_a_job_without_a_token_still_uploads(self) -> None:
        self.rust.write_text(REPORT)
        taken, sent = self.run_upload(Reply(202, "{}"), None)
        self.assertTrue(taken)
        self.assertEqual([bearer for _, _, bearer in sent], [None])

    def test_a_refused_or_unanswered_upload_is_reported_as_not_taken(self) -> None:
        self.rust.write_text(REPORT)
        for reply in (Reply(502, "bad gateway"), Reply(None, "")):
            with self.subTest(reply=reply):
                self.assertEqual(self.run_upload(reply, "fixture-token")[0], False)
