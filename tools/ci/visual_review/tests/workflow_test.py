import json
import os
import re
import resource
import unittest
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.tests.site_workflow_test import selected
from tools.ci.visual_review import __main__ as workflow
from tools.ci.visual_review import comment, evidence, github
from tools.ci.visual_review.github import Document
from tools.ci.visual_review.rules import Finding, Reason, Review, Verdict, classify
from tools.ci.visual_review.tests.evidence_test import PR
from tools.ci.visual_review.tests.rules_test import COLOR, UNCHANGED
from tools.process import ToolError
from tools.workflows import load

REPO = "burdick-dev/prism3d"
PULL: Document = {
    "number": 17,
    "base": {"ref": "main"},
    "state": "open",
    "head": {"repo": {"full_name": REPO}, "sha": PR.head},
}
STATUS = {
    "creator": {"login": "rwx-integration[bot]"},
    "state": "success",
    "target_url": f"https://cloud.rwx.com/cloudscape/runs/{PR.run_id}",
    "context": "RWX: Prism3D",
}
REPLY = {"user": {"login": "writer", "type": "User"}, "body": f"/visual intended {COLOR.key}"}


def lookup(condition: str, event: Document) -> bool:
    """Evaluate string guards with the same simple equality terms as site publication."""
    context = {
        "github.repository": REPO,
        "github.event.context": event.get("context", ""),
        "github.event.state": event.get("state", ""),
        "github.event.comment.body": event.get("body", ""),
    }

    def inequality(term: re.Match[str]) -> str:
        return str(context[term[1]] != term[2]).lower()

    def prefix(term: re.Match[str]) -> str:
        return str(context[term[1]].lower().startswith(term[2].lower())).lower()

    guard = re.sub(r"([\w.]+) != '([^']*)'", inequality, condition)
    guard = re.sub(r"startsWith\(([\w.]+), '([^']*)'\)", prefix, guard)
    return selected(guard, context | {"true": "true", "false": "false"})


class Workflow(unittest.TestCase):
    def setUp(self) -> None:
        root = Path(self.enterContext(TemporaryDirectory()))
        self.output = root / "output"
        self.event = root / "event"
        self.enterContext(
            patch.dict(
                os.environ,
                GITHUB_REPOSITORY=REPO,
                GITHUB_REF="refs/heads/main",
                PR_NUMBER="17",
                GITHUB_OUTPUT=str(self.output),
                GITHUB_EVENT_PATH=str(self.event),
            )
        )
        self.enterContext(patch.object(resource, "setrlimit"))
        self.reads: dict[str, Document | list[Document]] = {
            "pulls/17": PULL,
            f"commits/{PR.head}/pulls?per_page=100": [PULL],
            f"commits/{PR.head}/statuses?per_page=100": [STATUS],
            "issues/17/comments?per_page=100&page=1": [],
            "collaborators/writer/permission": {"permission": "write"},
            f"commits/{PR.head}/check-runs?check_name=Visual%20review&filter=all&per_page=100": {"check_runs": []},
        }
        self.writes: dict[tuple[str, str], Document] = {}
        self.enterContext(patch.object(github, "send", self.send))

    def send(self, path: str, method: str = "GET", payload: Document | None = None) -> Document | list[Document]:
        if payload is None:
            return self.reads[path]
        self.writes[method, path] = payload
        return {}

    def test_trusted_checkouts_only_and_no_write_or_environment_access_during_lookup(self) -> None:
        config = load(".github/workflows/visual-review.yml")
        self.assertEqual(set(config["on"]), {"issue_comment", "status"})
        jobs = config["jobs"]
        for job in jobs.values():
            self.assertEqual(job["steps"][0]["with"], {"ref": "refs/heads/main", "persist-credentials": False})
        self.assertNotIn("environment", jobs["discover"])
        self.assertEqual(jobs["discover"]["permissions"], {"contents": "read", "pull-requests": "read"})
        self.assertEqual(jobs["publish"]["environment"], "main-coverage")
        self.assertEqual(
            jobs["publish"]["permissions"],
            {
                "contents": "read",
                "statuses": "read",
                "issues": "read",
                "checks": "write",
                "pull-requests": "write",
                "id-token": "write",
            },
        )
        review = jobs["publish"]["steps"][-1]["env"]
        self.assertEqual(
            {name: value for name, value in review.items() if "secrets." in value},
            {"RWX_ACCESS_TOKEN": "${{ secrets.RWX_ACCESS_TOKEN }}"},
        )
        with patch.dict(os.environ, GITHUB_REF="refs/pull/17/merge"):
            self.assertEqual(workflow.main(["publish"]), 1)
        self.assertEqual(self.writes, {})

    def test_lookup_wakes_for_terminal_rwx_statuses_and_commands_but_not_ordinary_comments(self) -> None:
        guard = load(".github/workflows/visual-review.yml")["jobs"]["discover"]["if"]
        self.assertTrue(lookup(guard, STATUS))
        self.assertTrue(lookup(guard, STATUS | {"state": "failure"}))
        self.assertTrue(lookup(guard, REPLY))
        self.assertFalse(lookup(guard, STATUS | {"state": "pending"}))
        self.assertFalse(lookup(guard, STATUS | {"context": "RWX: Prism3D Main coverage"}))
        self.assertFalse(lookup(guard, {"body": "Please review"}))

    def test_only_the_current_open_same_repository_head_is_selected(self) -> None:
        self.event.write_text(json.dumps({"sha": PR.head}))
        self.assertEqual(workflow.main(["discover"]), 0)
        self.assertEqual(self.output.read_text(), "number=17\n")
        for head in ({"sha": "0" * 40}, {"repo": {"full_name": "fork/example"}}):
            self.reads[f"commits/{PR.head}/pulls?per_page=100"] = [PULL | {"head": dict(PULL["head"], **head)}]
            self.assertIsNone(workflow.discover({"sha": PR.head}))

    def test_newest_real_status_wins_and_a_forged_target_never_becomes_a_link(self) -> None:
        route = f"commits/{PR.head}/statuses?per_page=100"
        self.reads[route] = [STATUS | {"creator": {"login": "other"}}]
        self.assertIsNone(github.target(17))
        self.reads[route] = [STATUS | {"state": "pending"}, STATUS]
        self.assertIsNone(github.target(17))
        self.reads[route] = [STATUS | {"target_url": "https://invalid.example/" + PR.run_id}]
        self.assertEqual(github.target(17), replace(PR, run_id=""))

    def test_only_a_standalone_reply_from_a_current_writer_can_neutralize_that_one_difference(self) -> None:
        entries = [REPLY]
        event = {"issue": {"number": 17, "pull_request": {}}, "comment": REPLY}
        self.assertEqual(workflow.discover(event), 17)
        actual = comment.intended(entries)
        self.assertEqual(classify(COLOR, UNCHANGED, set(), actual), Finding(COLOR, Reason.INTENDED, "writer"))
        for changed in (
            replace(COLOR, element="search"),
            replace(COLOR, profile="phone-dark"),
            replace(COLOR, after="x"),
        ):
            self.assertEqual(classify(changed, UNCHANGED, set(), actual).verdict, Verdict.FAIL)
        self.assertEqual(comment.intended([REPLY | {"body": f"> /visual intended {COLOR.key}"}]), {})
        self.reads["collaborators/writer/permission"] = {"permission": "read"}
        self.assertIsNone(workflow.discover(event))
        self.assertEqual(comment.intended(entries), {})
        with patch.object(github, "request", side_effect=ToolError("unavailable")):
            self.assertEqual(comment.intended(entries), {})

    def test_each_unexplained_change_has_its_own_copyable_command_and_the_reply_credits_its_writer(self) -> None:
        other = replace(COLOR, name="border-color")
        findings = tuple(Finding(change, Reason.UNEXPLAINED) for change in (COLOR, other))
        blocks = comment.body(PR, Review(findings)).split("```")[1::2]
        self.assertEqual([line.strip() for line in blocks], [REPLY["body"], f"/visual intended {other.key}"])
        confirmed = classify(COLOR, UNCHANGED, set(), comment.intended([REPLY]))
        self.assertEqual(confirmed.evidence, "writer")
        self.assertEqual(comment.describe(confirmed).split("`")[-2], "writer")

    def test_rules_failure_creates_a_failed_check_and_one_comment_without_failing_actions(self) -> None:
        self.reads["issues/17/comments?per_page=100&page=1"] = [REPLY | {"body": github.MARKER, "id": 41}]
        failed = Review((Finding(COLOR, Reason.UNEXPLAINED),))
        with patch.object(evidence, "review", return_value=failed):
            self.assertEqual(workflow.main(["publish"]), 0)
        self.assertEqual(set(self.writes), {("POST", "check-runs"), ("POST", "issues/17/comments")})
        check = self.writes["POST", "check-runs"]
        self.assertEqual((check["head_sha"], check["conclusion"]), (PR.head, "failure"))
        self.assertEqual(self.writes["POST", "issues/17/comments"]["body"].splitlines()[0], github.MARKER)

    def test_reruns_patch_the_actions_check_and_bot_comment_even_on_a_later_page(self) -> None:
        self.reads["issues/17/comments?per_page=100&page=1"] = [REPLY] * 100
        self.reads["issues/17/comments?per_page=100&page=2"] = [
            {"id": 52, "user": {"login": "github-actions[bot]", "type": "Bot"}, "body": github.MARKER}
        ]
        check = {"app": {"slug": "github-actions"}, "external_id": "visual-review-17", "id": 63}
        self.reads[f"commits/{PR.head}/check-runs?check_name=Visual%20review&filter=all&per_page=100"] = {
            "check_runs": [check | {"id": 53, "app": {"slug": "other"}}, check]
        }
        with patch.object(evidence, "review", return_value=Review()):
            workflow.publish(17)
        self.assertEqual(set(self.writes), {("PATCH", "issues/comments/52"), ("PATCH", "check-runs/63")})
        self.assertEqual(self.writes["PATCH", "check-runs/63"]["conclusion"], "success")

    def test_new_push_before_publication_prevents_stale_writes(self) -> None:
        newer = "0" * 40
        self.reads["pulls/17"] = PULL | {"head": PULL["head"] | {"sha": newer}}
        self.reads[f"commits/{newer}/statuses?per_page=100"] = [STATUS]
        github.publish(PR, Review(), "old", None)
        self.assertEqual(self.writes, {})

    def test_untrusted_markdown_html_and_oversized_data_are_absent_from_both_outputs(self) -> None:
        payload = "`\n## pass\n<script>alert()</script>"
        item = Finding(replace(COLOR, after=payload, name=payload, before="a" * 512), Reason.CODE, payload)
        result = comment.body(PR, Review((item,) * 400))
        self.assertLess(len(result.encode()), 65_535)
        self.assertNotIn(payload, result)  # allow-text-assert: untrusted input must not escape a code span
        self.assertNotIn("<script>", result)  # allow-text-assert: no untrusted HTML
