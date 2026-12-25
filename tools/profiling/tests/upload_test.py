import unittest
from collections.abc import Mapping
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.profiling.upload import Outcome, Result, form_fields, upload
from tools.repowise import Reply

ACCEPTED = '{"status":"accepted","details_url":"https://example.test/run"}'


class Upload(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.evidence = Path(directory.name) / "profile"
        self.evidence.write_text("catalog::open 1\n")
        self.sent: list[tuple[Path, Mapping[str, str], str]] = []
        self.env = {
            "EVIDENCE": str(self.evidence),
            "INPUT_FORMAT": "collapsed",
            "WORKLOAD": "filament-service check-catalog",
            "CLASS": "entry_point",
            "VALUE_KIND": "cpu",
            "GITHUB_REPOSITORY": "example/workshop",
            "GITHUB_SHA": "a" * 40,
            "GITHUB_WORKSPACE": "/work",
        }

    def run_upload(self, reply: Reply, token: str | None = "fixture-token") -> Result:
        def send(evidence: Path, fields: Mapping[str, str], bearer: str) -> Reply:
            self.sent.append((evidence, fields, bearer))
            return reply

        return upload(self.env, lambda: token, send)

    def test_http_202_with_one_accepted_answer_is_accepted(self) -> None:
        reply = Reply(202, ACCEPTED)
        self.assertEqual(self.run_upload(reply), Result(Outcome.ACCEPTED, reply))
        self.assertEqual([(path, bearer) for path, _, bearer in self.sent], [(self.evidence, "fixture-token")])

    def test_anything_but_202_with_exactly_one_accepted_object_is_not_accepted(self) -> None:
        for reply in [
            Reply(502, '{"status":"error","request_id":"fixture-request"}'),
            Reply(200, '{"status":"accepted"}'),
            Reply(202, '{"status":"refused"}'),
            Reply(202, "not JSON"),
            Reply(202, '{"status":"accepted"}\n{"status":"accepted"}'),
            Reply(202, '["accepted"]'),
        ]:
            with self.subTest(reply=reply):
                self.assertEqual(self.run_upload(reply), Result(Outcome.NOT_ACCEPTED, reply))

    def test_a_request_with_no_answer_fails(self) -> None:
        reply = Reply(None, "")
        self.assertEqual(self.run_upload(reply), Result(Outcome.REQUEST_FAILED, reply))

    def test_a_missing_or_empty_evidence_file_fails_without_sending(self) -> None:
        self.evidence.write_text("")
        self.assertEqual(self.run_upload(Reply(202, ACCEPTED)), Result(Outcome.NO_EVIDENCE))
        self.evidence.unlink()
        self.assertEqual(self.run_upload(Reply(202, ACCEPTED)), Result(Outcome.NO_EVIDENCE))
        self.assertEqual(self.sent, [])

    def test_a_missing_token_fails_without_sending(self) -> None:
        for token in (None, ""):
            self.assertEqual(self.run_upload(Reply(202, ACCEPTED), token), Result(Outcome.NO_TOKEN))
        self.assertEqual(self.sent, [])

    def test_a_profile_names_its_format_class_and_clock(self) -> None:
        self.assertEqual(
            form_fields(self.env),
            {
                "input_format": "collapsed",
                "value_kind": "cpu",
                "repository": "example/workshop",
                "commit": "a" * 40,
                "workload": "filament-service check-catalog",
                "environment": "linux-ci",
                "checkout_root": "/work",
                "class": "entry_point",
            },
        )

    def test_a_benchmark_is_sent_without_a_clock(self) -> None:
        for input_format in ("hyperfine", "repowise-evidence-v1"):
            with self.subTest(input_format=input_format):
                fields = form_fields(self.env | {"VALUE_KIND": "", "CLASS": "benchmark", "INPUT_FORMAT": input_format})
                self.assertNotIn("value_kind", fields)
                self.assertEqual((fields["class"], fields["input_format"]), ("benchmark", input_format))
