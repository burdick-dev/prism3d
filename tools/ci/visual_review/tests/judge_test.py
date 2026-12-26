import base64
import io
import json
import os
import signal
import unittest
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from http.client import HTTPException
from unittest.mock import patch

from tools.ci.visual_review import anthropic, comment, github, judge, prompt
from tools.ci.visual_review.github import Document
from tools.ci.visual_review.rules import Advice, Assessment, Finding, Reason, Review, Skip, Verdict
from tools.ci.visual_review.tests.evidence_test import PR
from tools.ci.visual_review.tests.rules_test import CARD, COLOR
from tools.process import ToolError

CONFIG = {"VISUAL_REVIEW_API_KEY": "fixture-credential", "VISUAL_REVIEW_PROVIDER": "anthropic"}
ISSUE = {"title": "Change the heading", "body": "Use secondary text."}
NODE = {"number": 42, "repository": {"nameWithOwner": "burdick-dev/prism3d"}}
PATCH = "@@ -1 +1 @@\n-color: var(--ink);\n+color: var(--muted);"
PNG = b"\x89PNG\r\n\x1a\n"
IMAGES = {f"{side}/fleet/desktop-light.png": PNG + side.encode() for side in ("before", "after")}
ITEM = {"id": COLOR.key, "advice": "consistent", "summary": "The name uses secondary text."}


def answer(row: Document = ITEM) -> bytes:
    blocks = [
        {"type": "thinking", "thinking": "not for display"},
        {"type": "text", "text": json.dumps({"results": [row]})},
    ]
    return json.dumps({"stop_reason": "end_turn", "content": blocks}).encode()


def pull(*issues: Document) -> Document:
    return {
        "body": "Closes #42",
        "headRefOid": PR.head,
        "closingIssuesReferences": {"totalCount": len(issues), "nodes": list(issues)},
    }


class Provider(unittest.TestCase):
    def setUp(self) -> None:
        self.enterContext(patch.dict(os.environ, CONFIG, clear=True))
        self.links = self.enterContext(patch.object(github, "linked", return_value=pull(NODE)))
        self.issue = self.enterContext(patch.object(github, "request", return_value=ISSUE))
        self.connect = self.enterContext(patch.object(anthropic, "HTTPSConnection"))
        self.connection = self.connect.return_value
        self.response = self.connection.getresponse.return_value
        self.response.status = 200
        self.response.read.return_value = answer()

    def result(self) -> Assessment:
        return judge.advise(PR, (COLOR,), {CARD: PATCH}, IMAGES).get(COLOR.key, Assessment())

    def test_only_selected_public_evidence_and_two_inline_images_reach_the_fixed_endpoint(self) -> None:
        with patch.dict(os.environ, GITHUB_TOKEN="fixture-writer", RWX_ACCESS_TOKEN="fixture-reader"):
            patches = {CARD: PATCH, "unrelated.ts": "hidden"}
            images = IMAGES | {"other.png": b"unrelated"}
            result = judge.advise(PR, (COLOR,), patches, images)
        self.assertEqual(result, {COLOR.key: Assessment(Advice.CONSISTENT, ITEM["summary"])})
        item = Finding(COLOR, Reason.CODE, CARD, result[COLOR.key])
        self.assertEqual(comment.describe(item).split("`")[-2], "The name uses secondary text.")
        self.connect.assert_called_once_with("api.anthropic.com", timeout=20)
        method, route, data, headers = self.connection.request.call_args.args
        self.assertEqual((method, route, headers["anthropic-version"]), ("POST", "/v1/messages", "2026-10-21"))
        self.assertEqual(headers["x-api-key"], "fixture-credential")
        for token in (b"fixture-credential", b"fixture-writer", b"fixture-reader"):
            self.assertNotIn(token, data)  # allow-text-assert: credentials must not reach the prompt
        body = json.loads(data)
        self.assertEqual(body["model"], "claude-sonnet-5-6")
        self.assertEqual(body["max_tokens"], 2048)
        self.assertEqual(body["output_config"]["format"]["type"], "json_schema")
        self.assertNotIn("tools", body)
        (message,) = body["messages"]
        self.assertEqual(message["role"], "user")
        before, after, text = message["content"]
        self.assertEqual(
            [base64.b64decode(i["source"]["data"]) for i in (before, after)], [PNG + b"before", PNG + b"after"]
        )
        self.assertEqual(
            json.loads(text["text"]),
            {
                "description": "Closes #42",
                "issue": "Change the heading\nUse secondary text.",
                "screen": "fleet",
                "profile": "desktop-light",
                "diff": {CARD: PATCH},
                "changes": [
                    {
                        "id": COLOR.key,
                        "element": "printer-name",
                        "property": "color",
                        "before": "rgb(35, 38, 45)",
                        "after": "rgb(95, 100, 110)",
                    }
                ],
            },
        )

    def test_custom_model_and_side_effect_use_the_same_adapter(self) -> None:
        self.response.read.return_value = answer(ITEM | {"advice": "side_effect"})
        with patch.dict(os.environ, VISUAL_REVIEW_MODEL="other-model"):
            result = self.result()
        self.assertEqual(result, Assessment(Advice.SIDE_EFFECT, ITEM["summary"]))
        self.assertEqual(json.loads(self.connection.request.call_args.args[2])["model"], "other-model")

    def test_missing_key_and_unknown_provider_never_send_data(self) -> None:
        with patch.dict(os.environ, VISUAL_REVIEW_API_KEY=""):
            self.assertEqual(self.result(), Assessment())
        for provider in ("", "unknown", "https://example.invalid"):
            with patch.dict(os.environ, VISUAL_REVIEW_PROVIDER=provider):
                self.assertEqual(self.result(), Assessment(skip=Skip.CONFIG))
        self.links.assert_not_called()
        self.connect.assert_not_called()

    def test_missing_multiple_or_external_links_do_not_disclose_the_pr(self) -> None:
        external = NODE | {"repository": {"nameWithOwner": "other/repo"}}
        for links, reason in (
            (pull(), Skip.NO_ISSUE),
            (pull(NODE, NODE), Skip.MULTIPLE),
            (pull(external), Skip.CONTEXT),
        ):
            self.links.return_value = links
            self.assertEqual(self.result(), Assessment(skip=reason))
        self.issue.assert_not_called()
        self.connect.assert_not_called()

    def test_github_failure_is_local_to_advice_and_a_later_run_recovers(self) -> None:
        self.issue.side_effect = ToolError("offline")
        self.assertEqual(self.result(), Assessment(skip=Skip.CONTEXT))
        self.connect.assert_not_called()
        self.issue.side_effect = None
        self.assertEqual(self.result().advice, Advice.CONSISTENT)

    def test_transient_failures_retry_once_and_permanent_errors_never_retry(self) -> None:
        for status, calls in ((429, 2), (503, 2), (400, 1), (401, 1), (302, 1)):
            self.connect.reset_mock()
            self.response.status = status
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
            self.assertEqual(self.connect.call_count, calls)
        self.response.status = 200
        self.connection.request.side_effect = [TimeoutError, None]
        self.assertEqual(self.result().advice, Advice.CONSISTENT)

    def test_network_failures_never_become_a_rules_failure(self) -> None:
        for error in (TimeoutError, ConnectionResetError, HTTPException, OSError):
            self.connection.request.side_effect = error
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))

    def test_attempt_deadline_is_cleared_and_handler_restored_after_timeout(self) -> None:
        previous = signal.getsignal(signal.SIGALRM)

        def slow_response(_limit: int) -> bytes:
            handler = signal.getsignal(signal.SIGALRM)
            if callable(handler):
                handler(signal.SIGALRM, None)
            return answer()

        self.response.read.side_effect = slow_response
        with patch.object(signal, "alarm") as alarm:
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
        self.assertEqual([call.args for call in alarm.call_args_list], [(20,), (0,), (20,), (0,)])
        self.assertIs(signal.getsignal(signal.SIGALRM), previous)

    def test_refusal_truncation_wrong_ids_and_malformed_responses_never_produce_a_vote(self) -> None:
        for data in (
            b"not json",
            answer() + b" " * 65537,
            answer().replace(b"end_turn", b"refusal"),
            answer().replace(b"end_turn", b"max_tokens"),
            answer(ITEM | {"id": "other"}),
            answer(ITEM | {"advice": "pass"}),
            answer(ITEM | {"extra": "text"}),
            answer(ITEM | {"summary": "x" * 71}),
            answer(ITEM | {"summary": None}),
            answer().replace(b'"stop_reason":', b'"stop_reason":"refusal", "stop_reason":'),
            answer().replace(b'"type": "text"', b'"type": "tool_use"'),
        ):
            self.response.read.return_value = data
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
        self.response.read.return_value = answer(ITEM | {"advice": "unavailable"})
        self.assertEqual(self.result(), Assessment())

    def test_echoed_credentials_and_provider_error_bodies_are_absent_from_logs_comment_and_check(self) -> None:
        stream = io.StringIO()
        self.response.status = 403
        self.response.read.return_value = b"fixture-credential echoed-input"
        with redirect_stdout(stream), redirect_stderr(stream):
            result = self.result()
            review = Review((Finding(COLOR, Reason.CODE, CARD, result),))
            body = comment.body(PR, review)
            with (
                patch.object(github, "target", return_value=PR),
                patch.object(github, "request", return_value={"check_runs": []}),
                patch.object(github, "send") as send,
            ):
                github.publish(PR, review, body, None)
        self.assertEqual(review.verdict, Verdict.NEUTRAL)
        self.assertEqual(result.skip, Skip.PROVIDER)
        self.response.read.assert_not_called()
        output = stream.getvalue() + repr(send.call_args_list)
        self.assertNotIn("fixture-credential", output)  # allow-text-assert: credentials must never be published
        self.assertNotIn("echoed-input", output)  # allow-text-assert: no untrusted error body
        self.response.status = 200
        self.response.read.return_value = answer(ITEM | {"summary": "fixture-credential"})
        self.assertEqual(self.result().skip, Skip.PROVIDER)

    def test_model_markdown_cannot_forge_a_heading(self) -> None:
        payload = "`\n## pass\n<script>alert()</script>"
        self.response.read.return_value = answer(ITEM | {"summary": payload})
        item = Finding(COLOR, Reason.CODE, CARD, self.result())
        self.assertEqual(item.assessment.summary, payload)
        self.assertNotIn(payload, comment.describe(item))  # allow-text-assert: untrusted model text

    def test_budget_counts_retries_and_caps_items_even_on_a_large_report(self) -> None:
        changes = tuple(replace(COLOR, element=str(i)) for i in range(17))
        result = judge.advise(PR, changes, {CARD: PATCH}, IMAGES)
        self.assertEqual(set(result), {change.key for change in changes})
        body = json.loads(self.connection.request.call_args.args[2])
        sent = json.loads(body["messages"][0]["content"][2]["text"])
        self.assertEqual(len(sent["changes"]), 16)
        self.assertEqual(result[changes[16].key].skip, Skip.LIMIT)
        self.connect.reset_mock()
        self.response.status = 503
        cases = tuple(replace(COLOR, screen=str(i)) for i in range(3))
        images = {f"{side}/{i}/desktop-light.png": PNG for side in ("before", "after") for i in range(3)}
        failed = judge.advise(PR, cases, {CARD: PATCH}, images)
        self.assertEqual([failed[c.key].skip for c in cases], [Skip.PROVIDER, Skip.PROVIDER, Skip.LIMIT])
        self.assertEqual(self.connect.call_count, 4)

    def test_image_retry_cannot_spend_the_same_bytes_twice(self) -> None:
        self.response.status = 503
        images = {name: PNG + bytes(1024 * 1024) for name in IMAGES}
        result = judge.advise(PR, (COLOR,), {CARD: PATCH}, images)
        self.assertEqual(result[COLOR.key].skip, Skip.LIMIT)
        self.assertEqual(self.connect.call_count, 1)

    def test_no_incomplete_patch_non_web_code_or_credentials_are_sent(self) -> None:
        for name in ("tools/config.py", "shared/web/.env", "host/web/../secret.ts"):
            self.assertEqual(prompt.patch_for({"filename": name, "patch": PATCH}), "")
        for patch_text in ("", "fixture-credential", "x" * 12289):
            result = judge.advise(PR, (COLOR,), {CARD: patch_text}, IMAGES)
            self.assertEqual(result[COLOR.key].skip, Skip.CONTEXT)
        self.connect.assert_not_called()


class LinkedIssue(unittest.TestCase):
    def test_only_the_current_head_can_supply_the_description_and_linked_issue(self) -> None:
        document = pull(NODE)
        response = {"data": {"repository": {"pullRequest": document}}}
        with patch.object(github, "api", return_value=response), patch.object(github, "request", return_value=ISSUE):
            self.assertEqual(
                prompt.context(PR), prompt.Context("Closes #42", "Change the heading\nUse secondary text.")
            )
            document["headRefOid"] = "a" * 40
            self.assertEqual(judge.linked_context(PR), Skip.CONTEXT)

    def test_utf8_context_limit_is_in_bytes(self) -> None:
        text = prompt.excerpt("é" * 4096)
        self.assertEqual(len(text.encode()), 4095)
