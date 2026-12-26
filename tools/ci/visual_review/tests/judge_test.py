import base64
import io
import json
import os
import signal
import unittest
from collections.abc import Callable
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from http.client import HTTPException
from unittest.mock import patch

from tools.ci.visual_review import comment, github, https, judge, prompt
from tools.ci.visual_review.github import Document
from tools.ci.visual_review.rules import Advice, Assessment, Finding, Reason, Review, Skip, Verdict
from tools.ci.visual_review.tests.evidence_test import CONFIG as SETTINGS
from tools.ci.visual_review.tests.evidence_test import PR
from tools.ci.visual_review.tests.rules_test import CARD, COLOR
from tools.process import ToolError

RUNNER = "run-actions-1-azure-eastus.actions.githubusercontent.com"
CONFIG = SETTINGS | {
    "ACTIONS_ID_TOKEN_REQUEST_URL": f"https://{RUNNER}/idtoken/1?api-version=2.0",
    "ACTIONS_ID_TOKEN_REQUEST_TOKEN": "fixture-runner",
}
IDENTITY = "/idtoken/1"
EXCHANGE = "/v1/oauth/token"
MESSAGES = "/v1/messages"
ISSUE = {"title": "Change the heading", "body": "Use secondary text."}
NODE = {"number": 42, "repository": {"nameWithOwner": "prism3d-app/prism3d"}}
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


Sent = tuple[str, str, str, bytes | None, dict[str, str]]


class Wire:
    """Stands in for every HTTPS connection: the runner, the token exchange and the model."""

    def __init__(self) -> None:
        self.sent: list[Sent] = []
        self.bodies_read: list[str] = []
        self.statuses: dict[str, int] = {}
        self.errors: dict[str, list[type[BaseException]]] = {}
        self.replies: dict[str, bytes | Callable[[], bytes]] = {
            IDENTITY: lambda: json.dumps({"value": f"runner.token.{self.count(IDENTITY)}"}).encode(),
            EXCHANGE: json.dumps({"access_token": "fixture-credential", "token_type": "Bearer"}).encode(),
            MESSAGES: answer(),
        }
        self.host = self.route = ""

    def __call__(self, host: str, timeout: int) -> "Wire":
        self.host, self.timeout = host, timeout
        return self

    def request(self, method: str, route: str, body: bytes | None, headers: dict[str, str]) -> None:
        self.route = route.partition("?")[0]
        self.sent.append((self.host, method, route, body, headers))
        if self.errors.get(self.route):
            raise self.errors[self.route].pop(0)

    def getresponse(self) -> "Wire":
        return self

    @property
    def status(self) -> int:
        return self.statuses.get(self.route, 200)

    def read(self, _limit: int) -> bytes:
        self.bodies_read.append(self.route)
        reply = self.replies[self.route]
        return reply() if callable(reply) else reply

    def close(self) -> None:
        self.host = ""

    def to(self, route: str) -> list[Sent]:
        return [sent for sent in self.sent if sent[2].partition("?")[0] == route]

    def count(self, route: str) -> int:
        return len(self.to(route))


class Provider(unittest.TestCase):
    def setUp(self) -> None:
        self.enterContext(patch.dict(os.environ, CONFIG, clear=True))
        self.links = self.enterContext(patch.object(github, "linked", return_value=pull(NODE)))
        self.issue = self.enterContext(patch.object(github, "request", return_value=ISSUE))
        self.wire = Wire()
        self.enterContext(patch.object(https, "HTTPSConnection", self.wire))

    def result(self) -> Assessment:
        return judge.advise(PR, (COLOR,), {CARD: PATCH}, IMAGES).get(COLOR.key, Assessment())

    def test_the_job_signs_in_with_a_new_runner_token_and_no_stored_credential(self) -> None:
        self.assertEqual(self.result().advice, Advice.CONSISTENT)
        (host, method, route, body, headers), (exchange,) = self.wire.to(IDENTITY)[0], self.wire.to(EXCHANGE)
        self.assertEqual((host, method, body), (RUNNER, "GET", None))
        self.assertEqual(route, f"{IDENTITY}?api-version=2.0&audience=https%3A%2F%2Fapi.anthropic.com")
        self.assertEqual(headers, {"authorization": "Bearer fixture-runner"})
        self.assertEqual(exchange[:3], ("api.anthropic.com", "POST", EXCHANGE))
        self.assertEqual(exchange[4], {"content-type": "application/json"})
        self.assertEqual(
            json.loads(exchange[3] or b""),
            {
                "grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer",
                "assertion": "runner.token.1",
                "federation_rule_id": "fdrl_fixture",
                "organization_id": "00000000-0000-0000-0000-000000000000",
            },
        )
        with patch.dict(os.environ, VISUAL_REVIEW_WORKSPACE="wrkspc_fixture"):
            self.result()
        self.assertEqual(json.loads(self.wire.to(EXCHANGE)[-1][3] or b"")["workspace_id"], "wrkspc_fixture")

    def test_one_sign_in_serves_every_capture_in_a_run(self) -> None:
        cases = tuple(replace(COLOR, screen=str(i)) for i in range(3))
        images = {f"{side}/{i}/desktop-light.png": PNG for side in ("before", "after") for i in range(3)}
        judge.advise(PR, cases, {CARD: PATCH}, images)
        counts = [self.wire.count(route) for route in (IDENTITY, EXCHANGE, MESSAGES)]
        self.assertEqual(counts, [1, 1, 3])

    def test_a_failed_sign_in_retries_once_with_another_runner_token_and_sends_no_evidence(self) -> None:
        for route in (IDENTITY, EXCHANGE):
            for status, tries in ((429, 2), (503, 2), (400, 1), (401, 1), (302, 1)):
                self.wire.sent.clear()
                self.wire.statuses = {route: status}
                self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
                self.assertEqual((self.wire.count(route), self.wire.count(MESSAGES)), (tries, 0))
        self.wire.sent.clear()
        self.wire.statuses = {}
        self.wire.errors = {EXCHANGE: [TimeoutError]}
        self.assertEqual(self.result().advice, Advice.CONSISTENT)
        tokens = [json.loads(sent[3] or b"")["assertion"] for sent in self.wire.to(EXCHANGE)]
        self.assertEqual(tokens, ["runner.token.1", "runner.token.2"])
        for error in (ConnectionResetError, HTTPException, OSError):
            self.wire.errors = {IDENTITY: [error, error]}
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))

    def test_the_runner_secret_only_goes_to_github_over_https(self) -> None:
        for address in (
            "",
            f"http://{RUNNER}/idtoken/1?api-version=2.0",
            f"https://{RUNNER}:8443/idtoken/1?api-version=2.0",
            "https://actions.githubusercontent.com.example.invalid/idtoken/1",
            "https://example.invalid/idtoken/1",
        ):
            with patch.dict(os.environ, ACTIONS_ID_TOKEN_REQUEST_URL=address):
                self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
        with patch.dict(os.environ, ACTIONS_ID_TOKEN_REQUEST_TOKEN=""):
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
        self.assertEqual(self.wire.sent, [])

    def test_malformed_sign_in_replies_never_reach_the_model(self) -> None:
        token = self.wire.replies[EXCHANGE]
        for route, reply in (
            (IDENTITY, b"not json"),
            (IDENTITY, b"{}"),
            (IDENTITY, b'{"value": 7}'),
            (IDENTITY, b'{"value": "not a signed token"}'),
            (IDENTITY, b" " * 65537),
            (EXCHANGE, b"[]"),
            (EXCHANGE, b'{"access_token": ""}'),
            (EXCHANGE, b'{"access_token": null}'),
            (EXCHANGE, b'{"access_token": "line\\nbreak"}'),
            (EXCHANGE, b'{"access_token": "a", "access_token": "b"}'),
        ):
            self.wire.replies[route] = reply
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
            self.wire.replies[IDENTITY] = lambda: b'{"value": "runner.token.next"}'
            self.wire.replies[EXCHANGE] = token
        self.assertEqual(self.wire.count(MESSAGES), 0)
        self.assertEqual(self.result().advice, Advice.CONSISTENT)

    def test_only_selected_public_evidence_and_two_inline_images_reach_the_fixed_endpoint(self) -> None:
        with patch.dict(os.environ, GITHUB_TOKEN="fixture-writer", RWX_ACCESS_TOKEN="fixture-reader"):
            patches = {CARD: PATCH, "unrelated.ts": "hidden"}
            images = IMAGES | {"other.png": b"unrelated"}
            result = judge.advise(PR, (COLOR,), patches, images)
        self.assertEqual(result, {COLOR.key: Assessment(Advice.CONSISTENT, ITEM["summary"])})
        item = Finding(COLOR, Reason.CODE, CARD, result[COLOR.key])
        self.assertEqual(comment.describe(item).split("`")[-2], "The name uses secondary text.")
        ((host, method, route, data, headers),) = self.wire.to(MESSAGES)
        self.assertEqual((host, method, route, self.wire.timeout), ("api.anthropic.com", "POST", MESSAGES, 20))
        self.assertEqual(
            headers,
            {
                "content-type": "application/json",
                "anthropic-version": "2026-10-21",
                "authorization": "Bearer fixture-credential",
            },
        )
        for token in (b"fixture-credential", b"fixture-writer", b"fixture-reader", b"fixture-runner", b"runner.token"):
            self.assertNotIn(token, data or b"")  # allow-text-assert: credentials must not reach the prompt
        body = json.loads(data or b"")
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
        self.wire.replies[MESSAGES] = answer(ITEM | {"advice": "side_effect"})
        with patch.dict(os.environ, VISUAL_REVIEW_MODEL="other-model"):
            result = self.result()
        self.assertEqual(result, Assessment(Advice.SIDE_EFFECT, ITEM["summary"]))
        self.assertEqual(json.loads(self.wire.to(MESSAGES)[-1][3] or b"")["model"], "other-model")

    def test_no_rule_turns_the_judge_off_and_incomplete_settings_never_send_data(self) -> None:
        with patch.dict(os.environ, VISUAL_REVIEW_FEDERATION_RULE=""):
            self.assertEqual(self.result(), Assessment())
        for name, value in (
            ("VISUAL_REVIEW_PROVIDER", ""),
            ("VISUAL_REVIEW_PROVIDER", "unknown"),
            ("VISUAL_REVIEW_PROVIDER", "https://example.invalid"),
            ("VISUAL_REVIEW_FEDERATION_RULE", "not a rule"),
            ("VISUAL_REVIEW_ORGANIZATION", ""),
            ("VISUAL_REVIEW_WORKSPACE", "two words"),
            ("VISUAL_REVIEW_MODEL", "two words"),
        ):
            with patch.dict(os.environ, {name: value}):
                self.assertEqual(self.result(), Assessment(skip=Skip.CONFIG))
        self.links.assert_not_called()
        self.assertEqual(self.wire.sent, [])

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
        self.assertEqual(self.wire.sent, [])

    def test_github_failure_is_local_to_advice_and_a_later_run_recovers(self) -> None:
        self.issue.side_effect = ToolError("offline")
        self.assertEqual(self.result(), Assessment(skip=Skip.CONTEXT))
        self.assertEqual(self.wire.sent, [])
        self.issue.side_effect = None
        self.assertEqual(self.result().advice, Advice.CONSISTENT)

    def test_transient_failures_retry_once_and_permanent_errors_never_retry(self) -> None:
        for status, calls in ((429, 2), (503, 2), (400, 1), (401, 1), (302, 1)):
            self.wire.sent.clear()
            self.wire.statuses = {MESSAGES: status}
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
            self.assertEqual(self.wire.count(MESSAGES), calls)
        self.wire.statuses = {}
        self.wire.errors = {MESSAGES: [TimeoutError]}
        self.assertEqual(self.result().advice, Advice.CONSISTENT)

    def test_network_failures_never_become_a_rules_failure(self) -> None:
        for error in (TimeoutError, ConnectionResetError, HTTPException, OSError):
            self.wire.errors = {MESSAGES: [error, error]}
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))

    def test_attempt_deadline_is_cleared_and_handler_restored_after_timeout(self) -> None:
        previous = signal.getsignal(signal.SIGALRM)

        def slow_response() -> bytes:
            handler = signal.getsignal(signal.SIGALRM)
            if callable(handler):
                handler(signal.SIGALRM, None)
            return answer()

        self.wire.replies[MESSAGES] = slow_response
        with patch.object(signal, "alarm") as alarm:
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
        self.assertEqual([call.args for call in alarm.call_args_list], [(20,), (0,)] * 3)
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
            self.wire.replies[MESSAGES] = data
            self.assertEqual(self.result(), Assessment(skip=Skip.PROVIDER))
        self.wire.replies[MESSAGES] = answer(ITEM | {"advice": "unavailable"})
        self.assertEqual(self.result(), Assessment())

    def test_echoed_credentials_and_provider_error_bodies_are_absent_from_logs_comment_and_check(self) -> None:
        stream = io.StringIO()
        self.wire.statuses = {MESSAGES: 403}
        self.wire.replies[MESSAGES] = b"fixture-credential echoed-input"
        with redirect_stdout(stream), redirect_stderr(stream):
            result = self.result()
            review = Review((Finding(COLOR, Reason.CODE, CARD, result),))
            body = comment.body(PR, review)
            with (
                patch.object(github, "current_merge", return_value=github.MergeHead(PR.number, PR.head, PR.merge)),
                patch.object(github, "request", return_value={"check_runs": []}),
                patch.object(github, "send") as send,
            ):
                github.publish(PR, review, body, None)
        self.assertEqual(review.verdict, Verdict.NEUTRAL)
        self.assertEqual(result.skip, Skip.PROVIDER)
        self.assertNotIn(MESSAGES, self.wire.bodies_read)
        output = stream.getvalue() + repr(send.call_args_list)
        self.assertNotIn("fixture-credential", output)  # allow-text-assert: credentials must never be published
        self.assertNotIn("echoed-input", output)  # allow-text-assert: no untrusted error body
        self.wire.statuses = {}
        for secret in ("fixture-credential", "fixture-runner"):
            self.wire.replies[MESSAGES] = answer(ITEM | {"summary": secret})
            self.assertEqual(self.result().skip, Skip.PROVIDER)

    def test_model_markdown_cannot_forge_a_heading(self) -> None:
        payload = "`\n## pass\n<script>alert()</script>"
        self.wire.replies[MESSAGES] = answer(ITEM | {"summary": payload})
        item = Finding(COLOR, Reason.CODE, CARD, self.result())
        self.assertEqual(item.assessment.summary, payload)
        self.assertNotIn(payload, comment.describe(item))  # allow-text-assert: untrusted model text

    def test_budget_counts_retries_and_caps_items_even_on_a_large_report(self) -> None:
        changes = tuple(replace(COLOR, element=str(i)) for i in range(17))
        result = judge.advise(PR, changes, {CARD: PATCH}, IMAGES)
        self.assertEqual(set(result), {change.key for change in changes})
        body = json.loads(self.wire.to(MESSAGES)[-1][3] or b"")
        sent = json.loads(body["messages"][0]["content"][2]["text"])
        self.assertEqual(len(sent["changes"]), 16)
        self.assertEqual(result[changes[16].key].skip, Skip.LIMIT)
        self.wire.sent.clear()
        self.wire.statuses = {MESSAGES: 503}
        cases = tuple(replace(COLOR, screen=str(i)) for i in range(3))
        images = {f"{side}/{i}/desktop-light.png": PNG for side in ("before", "after") for i in range(3)}
        failed = judge.advise(PR, cases, {CARD: PATCH}, images)
        self.assertEqual([failed[c.key].skip for c in cases], [Skip.PROVIDER, Skip.PROVIDER, Skip.LIMIT])
        self.assertEqual(self.wire.count(MESSAGES), 4)

    def test_image_retry_cannot_spend_the_same_bytes_twice(self) -> None:
        self.wire.statuses = {MESSAGES: 503}
        images = {name: PNG + bytes(1024 * 1024) for name in IMAGES}
        result = judge.advise(PR, (COLOR,), {CARD: PATCH}, images)
        self.assertEqual(result[COLOR.key].skip, Skip.LIMIT)
        self.assertEqual(self.wire.count(MESSAGES), 1)

    def test_no_incomplete_patch_non_web_code_or_credentials_are_sent(self) -> None:
        for name in ("tools/config.py", "shared/web/.env", "host/web/../secret.ts"):
            self.assertEqual(prompt.patch_for({"filename": name, "patch": PATCH}), "")
        for patch_text in ("", "fixture-credential", "fixture-runner", "x" * 12289):
            result = judge.advise(PR, (COLOR,), {CARD: patch_text}, IMAGES)
            self.assertEqual(result[COLOR.key].skip, Skip.CONTEXT)
        self.assertEqual(self.wire.count(MESSAGES), 0)


class LinkedIssue(unittest.TestCase):
    def test_only_the_current_head_can_supply_the_description_and_linked_issue(self) -> None:
        document = pull(NODE)
        response = {"data": {"repository": {"pullRequest": document}}}
        with (
            patch.object(github, "api", return_value=response) as api,
            patch.object(github, "request", return_value=ISSUE),
        ):
            self.assertEqual(
                prompt.context(PR), prompt.Context("Closes #42", "Change the heading\nUse secondary text.")
            )
            self.assertEqual(
                api.call_args.args[2]["variables"], {"owner": "prism3d-app", "name": "prism3d", "number": PR.number}
            )
            document["headRefOid"] = "a" * 40
            self.assertEqual(judge.linked_context(PR), Skip.CONTEXT)

    def test_utf8_context_limit_is_in_bytes(self) -> None:
        text = prompt.excerpt("é" * 4096)
        self.assertEqual(len(text.encode()), 4095)
