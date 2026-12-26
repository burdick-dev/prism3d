import json
import os
import resource
import unittest
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.coverage.from_rwx import RWX_URL
from tools.ci.tests.site_workflow_test import selected
from tools.ci.visual_review import __main__ as workflow
from tools.ci.visual_review import comment, evidence, github
from tools.ci.visual_review.github import Document, MergeHead
from tools.ci.visual_review.rules import Finding, Note, Reason, Review, Verdict, classify
from tools.ci.visual_review.tests.evidence_test import PR
from tools.ci.visual_review.tests.rules_test import COLOR, UNCHANGED
from tools.process import ToolError
from tools.workflows import load

REPO = "prism3d-app/prism3d"
PULL: Document = {
    "number": 17,
    "base": {"ref": "main"},
    "state": "open",
    "merge_commit_sha": PR.merge,
    "mergeable": True,
    "head": {"repo": {"full_name": REPO}, "sha": PR.head, "ref": "change"},
}
RUN = {
    "head_sha": PR.head,
    "head_branch": "change",
    "head_repository": {"full_name": REPO},
    "event": "pull_request",
    "conclusion": "success",
}
STATUS = {
    "creator": {"login": "rwx-integration[bot]"},
    "state": "success",
    "target_url": f"https://cloud.rwx.com/prism3d/runs/{PR.run_id}",
    "context": "RWX: Prism3D",
}
REPLY = {"user": {"login": "writer", "type": "User"}, "body": f"/visual intended {COLOR.key}"}
ADVISORY = f"commits/{PR.merge}/check-runs?check_name=Visual%20review&filter=all&per_page=100"
PUBLISHED = f"commits/{PR.merge}/check-runs?check_name=Visual%20review%20published&filter=all&per_page=100"
STATUSES = f"commits/{PR.head}/statuses?per_page=100&page=1"
PULLS = f"commits/{PR.head}/pulls?per_page=100"
TESTED = MergeHead(PR.number, PR.head, PR.merge)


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
                GITHUB_EVENT_NAME="workflow_run",
                PR_NUMBER="17",
                PR_HEAD=PR.head,
                GITHUB_OUTPUT=str(self.output),
                GITHUB_EVENT_PATH=str(self.event),
            )
        )
        self.enterContext(patch.object(resource, "setrlimit"))
        self.reads: dict[str, Document | list[Document]] = {
            "pulls/17": PULL,
            PULLS: [PULL],
            STATUSES: [STATUS],
            "issues/17/comments?per_page=100&page=1": [],
            "collaborators/writer/permission": {"permission": "write"},
            ADVISORY: {"check_runs": []},
            PUBLISHED: {"check_runs": []},
        }
        self.writes: list[tuple[str, str, Document]] = []
        self.run_prs = {PR.run_id: PR.number}
        self.enterContext(patch.object(github, "send", self.send))
        self.enterContext(patch.object(evidence, "rwx", self.run_metadata))

    def run_metadata(self, *args: str) -> str:
        command, run_id, flag = args
        self.assertEqual((command, flag), ("results", "--json"))
        number = self.run_prs[run_id]
        return json.dumps(
            {
                "RepositorySlug": REPO,
                "DefinitionPath": ".rwx/benchmark.yml",
                "Trigger": "github.pull_request",
                "CommitSha": PR.head,
                "RunID": run_id,
                "Init": {"pr-number": str(number), "head-sha": PR.head, "merge-sha": f"refs/pull/{number}/merge"},
            }
        )

    def send(self, path: str, method: str = "GET", payload: Document | None = None) -> Document | list[Document]:
        if payload is None:
            return self.reads[path]
        self.writes.append((method, path, payload))
        return {}

    def test_pr_activity_requests_review_without_checkout_or_token(self) -> None:
        request = load(".github/workflows/visual-review-request.yml")
        self.assertEqual(
            request["on"],
            {"pull_request": {"branches": ["main"], "types": ["opened", "reopened", "synchronize"]}},
        )
        job = request["jobs"]["request"]
        self.assertEqual(request["permissions"], {})
        self.assertNotIn("permissions", job)
        self.assertNotIn("environment", job)
        self.assertTrue(all("uses" not in step and "env" not in step for step in job["steps"]))
        context = {"github.repository": REPO, "github.event.pull_request.head.repo.full_name": REPO}
        fork = context | {"github.event.pull_request.head.repo.full_name": "fork/example"}
        self.assertTrue(selected(job["if"], context))
        self.assertTrue(selected(job["if"], fork))
        self.assertFalse(selected(job["if"], context | {"github.repository": "fork/example"}))

    def test_trusted_checkouts_only_and_no_write_or_environment_access_during_lookup(self) -> None:
        config = load(".github/workflows/visual-review.yml")
        self.assertEqual(set(config["on"]), {"workflow_run", "workflow_dispatch"})
        request = load(".github/workflows/visual-review-request.yml")
        self.assertEqual(config["on"]["workflow_run"], {"workflows": [request["name"]], "types": ["completed"]})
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
        self.assertEqual(self.writes, [])

    def test_main_can_publish_from_a_pr_run_or_manual_dispatch(self) -> None:
        guard = load(".github/workflows/visual-review.yml")["jobs"]["discover"]["if"]
        context = {
            "github.repository": REPO,
            "github.ref": "refs/heads/main",
            "github.event_name": "workflow_run",
            "github.event.workflow_run.head_repository.full_name": REPO,
        }
        condition = " ".join(guard.split())
        self.assertTrue(selected(condition, context))
        fork = context | {"github.event.workflow_run.head_repository.full_name": "fork/example"}
        self.assertTrue(selected(condition, fork))
        self.assertTrue(selected(condition, fork | {"github.event_name": "workflow_dispatch"}))
        self.assertFalse(selected(condition, context | {"github.ref": "refs/heads/change"}))

    def test_only_the_current_open_head_from_the_request_repository_is_selected(self) -> None:
        event = {"workflow_run": RUN}
        self.event.write_text(json.dumps(event))
        self.assertEqual(workflow.main(["discover"]), 0)
        self.assertEqual(self.output.read_text().splitlines(), ["number=17", f"head={PR.head}"])
        for head in ({"sha": "0" * 40}, {"repo": {"full_name": "fork/example"}}, {"ref": "other"}):
            self.reads[PULLS] = [PULL | {"head": dict(PULL["head"], **head)}]
            self.assertIsNone(github.discover("workflow_run", event))
        self.reads[PULLS] = [PULL | {"state": "closed"}]
        self.assertIsNone(github.discover("workflow_run", event))

    def test_fork_head_requires_the_matching_repository_even_when_the_branch_and_sha_match(self) -> None:
        fork = PULL | {"head": PULL["head"] | {"repo": {"full_name": "external/prism3d"}}}
        event = {"workflow_run": RUN | {"head_repository": {"full_name": "external/prism3d"}}}
        self.reads[PULLS] = [PULL, fork | {"number": 18}]
        self.assertEqual(github.discover("workflow_run", event), (18, PR.head))
        self.reads[PULLS] = [PULL, fork | {"number": 18}, fork | {"number": 19}]
        self.assertIsNone(github.discover("workflow_run", event))

    def test_failed_cancelled_or_non_pr_requests_do_not_start_review(self) -> None:
        for change in (
            {"conclusion": "failure"},
            {"conclusion": "cancelled"},
            {"event": "push"},
            {"head_repository": None},
        ):
            self.assertIsNone(github.discover("workflow_run", {"workflow_run": RUN | change}))

    def test_manual_refresh_selects_an_open_pr_and_rejects_other_inputs(self) -> None:
        event = {"inputs": {"pr_number": "17"}}
        self.assertEqual(github.discover("workflow_dispatch", event), (17, PR.head))
        self.reads["pulls/17"] = PULL | {"state": "closed"}
        with self.assertRaises(ToolError):
            github.discover("workflow_dispatch", event)
        with self.assertRaises(ToolError):
            github.discover("workflow_dispatch", {"inputs": {"pr_number": "17/../18"}})

    def test_newest_real_status_wins_and_a_forged_target_never_becomes_a_link(self) -> None:
        self.reads[STATUSES] = [STATUS | {"creator": {"login": "other"}}]
        self.assertIsNone(evidence.target(TESTED))
        self.reads[STATUSES] = [STATUS | {"state": "pending"}, STATUS]
        self.assertIsNone(evidence.target(TESTED))
        self.reads[STATUSES] = [STATUS | {"target_url": "https://invalid.example/" + PR.run_id}, STATUS]
        self.assertIsNone(evidence.target(TESTED))

    def test_a_status_for_a_different_pr_on_the_same_sha_does_not_hide_this_prs_run(self) -> None:
        other = "e" * 32
        self.run_prs[other] = 18
        self.reads[STATUSES] = [STATUS | {"target_url": RWX_URL + other, "state": "pending"}, STATUS]
        self.assertEqual(evidence.target(TESTED), PR)
        self.run_prs[other] = 17
        self.assertIsNone(evidence.target(TESTED))

    def test_a_shared_head_searches_past_a_full_page_of_another_prs_statuses(self) -> None:
        other = "e" * 32
        self.run_prs[other] = 18
        page2 = f"commits/{PR.head}/statuses?per_page=100&page=2"
        self.reads[STATUSES] = [STATUS | {"target_url": RWX_URL + other}] * 100
        self.reads[page2] = [STATUS]
        with patch.object(evidence, "rwx", wraps=self.run_metadata) as metadata:
            self.assertEqual(evidence.target(TESTED), PR)
            self.assertEqual([entry.args[1] for entry in metadata.call_args_list], [other, PR.run_id])

    def test_a_full_page_with_a_pending_run_for_this_pr_does_not_read_older_pages(self) -> None:
        self.reads[STATUSES] = [STATUS | {"state": "pending"}] * 100
        self.assertIsNone(evidence.target(TESTED))

    def test_only_a_standalone_reply_from_a_current_writer_can_neutralize_that_one_difference(self) -> None:
        entries = [REPLY]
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

    def test_rules_failure_posts_a_red_verdict_and_a_successful_receipt_after_the_comment(self) -> None:
        self.reads["issues/17/comments?per_page=100&page=1"] = [REPLY | {"body": github.MARKER, "id": 41}]
        failed = Review((Finding(COLOR, Reason.UNEXPLAINED),))
        with patch.object(evidence, "review", return_value=failed):
            self.assertEqual(workflow.main(["publish"]), 0)
        self.assertEqual(
            [(method, path) for method, path, _ in self.writes],
            [("POST", "check-runs"), ("POST", "issues/17/comments"), ("POST", "check-runs")],
        )
        verdict, message, receipt = (payload for _, _, payload in self.writes)
        self.assertEqual(
            (verdict["name"], verdict["head_sha"], verdict["conclusion"]), (github.CHECK, PR.merge, "failure")
        )
        self.assertEqual(message["body"].splitlines()[0], github.MARKER)
        self.assertEqual(message["body"].split("\n", 1)[1], verdict["output"]["summary"])
        self.assertEqual(
            (receipt["name"], receipt["head_sha"], receipt["conclusion"]), (github.PUBLISHED, PR.merge, "success")
        )

    def test_comment_write_failure_does_not_report_publication_success(self) -> None:
        def send(path: str, method: str = "GET", payload: Document | None = None) -> Document | list[Document]:
            if (method, path) == ("POST", "issues/17/comments"):
                raise ToolError("comment write failed")
            return self.send(path, method, payload)

        with patch.object(github, "send", send), patch.object(evidence, "review", return_value=Review()):
            self.assertEqual(workflow.main(["publish"]), 1)
        self.assertEqual([payload["name"] for _, _, payload in self.writes], [github.CHECK])

    def test_pr_open_waits_for_rwx_even_if_no_status_exists_yet(self) -> None:
        self.reads[STATUSES] = []

        def complete(_: float) -> None:
            self.reads[STATUSES] = [STATUS | {"state": "failure"}]

        with patch.object(workflow, "sleep", complete), patch.object(evidence, "review", return_value=Review()):
            self.assertEqual(workflow.main(["publish"]), 0)
        self.assertEqual(self.writes[-1][2]["name"], github.PUBLISHED)

    def test_wait_timeout_fails_without_a_publication_receipt(self) -> None:
        self.reads[STATUSES] = [STATUS | {"state": "pending"}, STATUS]
        with patch.object(workflow, "monotonic", side_effect=[0, workflow.WAIT_SECONDS]):
            self.assertEqual(workflow.main(["publish"]), 1)
        self.assertEqual(self.writes, [])

    def test_unreadable_terminal_run_metadata_blocks_publication_until_it_recovers(self) -> None:
        with (
            patch.object(evidence, "rwx", side_effect=ValueError),
            patch.object(workflow, "monotonic", side_effect=[0, workflow.WAIT_SECONDS]),
        ):
            self.assertEqual(workflow.main(["publish"]), 1)
        self.assertEqual(self.writes, [])
        with patch.object(evidence, "review", return_value=Review(note=Note.REPORT)):
            self.assertEqual(workflow.main(["publish"]), 0)
        verdict, _, receipt = (payload for _, _, payload in self.writes)
        self.assertEqual((verdict["conclusion"], receipt["conclusion"]), ("neutral", "success"))

    def test_rwx_retry_during_review_never_publishes_the_superseded_result(self) -> None:
        old = Review((Finding(COLOR, Reason.UNEXPLAINED),))
        new = Review()
        retry = replace(PR, run_id="0" * 32)
        with (
            patch.object(evidence, "target", side_effect=[PR, None, retry, retry]),
            patch.object(evidence, "review", side_effect=[old, new]) as review,
            patch.object(workflow, "sleep"),
        ):
            self.assertEqual(workflow.main(["publish"]), 0)
        self.assertEqual([call.args[0] for call in review.call_args_list], [PR, retry])
        conclusions = [payload["conclusion"] for _, path, payload in self.writes if path == "check-runs"]
        self.assertEqual(conclusions, ["success", "success"])

    def test_a_waiting_request_does_not_publish_for_a_new_head(self) -> None:
        self.reads[STATUSES] = [STATUS | {"state": "pending"}]

        def push(_: float) -> None:
            self.reads["pulls/17"] = PULL | {"head": PULL["head"] | {"sha": "0" * 40}}

        with patch.object(workflow, "sleep", push):
            self.assertEqual(workflow.main(["publish"]), 0)
        self.assertEqual(self.writes, [])

    def test_reruns_patch_the_actions_check_and_bot_comment_even_on_a_later_page(self) -> None:
        self.reads["issues/17/comments?per_page=100&page=1"] = [REPLY] * 100
        self.reads["issues/17/comments?per_page=100&page=2"] = [
            {"id": 52, "user": {"login": "github-actions[bot]", "type": "Bot"}, "body": github.MARKER}
        ]
        check = {"app": {"slug": "github-actions"}, "external_id": "visual-review-17", "id": 63}
        self.reads[ADVISORY] = {"check_runs": [check | {"id": 53, "app": {"slug": "other"}}, check]}
        self.reads[PUBLISHED] = {"check_runs": [check | {"id": 64, "external_id": "visual-review-published-17"}]}
        with patch.object(evidence, "review", return_value=Review()):
            workflow.publish(17, PR.head)
        self.assertEqual(
            [(method, path) for method, path, _ in self.writes],
            [("PATCH", "check-runs/63"), ("PATCH", "issues/comments/52"), ("PATCH", "check-runs/64")],
        )
        self.assertEqual(self.writes[0][2]["conclusion"], "success")

    def test_new_push_before_publication_prevents_stale_writes(self) -> None:
        newer = "0" * 40
        self.reads["pulls/17"] = PULL | {"head": PULL["head"] | {"sha": newer}}
        self.assertFalse(github.publish(PR, Review(), "old", None))
        self.assertEqual(self.writes, [])

    def test_base_refresh_between_the_comment_and_receipt_does_not_publish_success(self) -> None:
        with patch.object(github, "current_merge", side_effect=[TESTED, replace(TESTED, merge="0" * 40)]):
            self.assertFalse(github.publish(PR, Review(), "old", None))
        self.assertEqual([payload["name"] for _, path, payload in self.writes if path == "check-runs"], [github.CHECK])

    def test_untrusted_markdown_html_and_oversized_data_are_absent_from_both_outputs(self) -> None:
        payload = "`\n## pass\n<script>alert()</script>"
        item = Finding(replace(COLOR, after=payload, name=payload, before="a" * 512), Reason.CODE, payload)
        result = comment.body(PR, Review((item,) * 400))
        self.assertLess(len(result.encode()), 65_535)
        self.assertNotIn(payload, result)  # allow-text-assert: untrusted input must not escape a code span
        self.assertNotIn("<script>", result)  # allow-text-assert: no untrusted HTML
