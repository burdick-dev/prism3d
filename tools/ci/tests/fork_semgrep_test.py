import unittest
from pathlib import Path
from unittest.mock import patch

from tools.ci import fork_semgrep
from tools.ci.visual_review import github
from tools.ci.visual_review.github import PullHead
from tools.process import ToolError
from tools.workflows import load

HEAD = "a" * 40
BASE = "b" * 40
MERGE = "c" * 40
PR = PullHead(17, HEAD)
SOURCE = Path("fork-source")
ENV = {
    "GITHUB_REPOSITORY": "burdick-dev/prism3d",
    "GITHUB_REF": "refs/heads/main",
    "GITHUB_EVENT_NAME": "workflow_run",
    "PR_NUMBER": "17",
    "PR_HEAD": HEAD,
    "SEMGREP_APP_TOKEN": "test-app-token",
}


class ForkSemgrep(unittest.TestCase):
    def test_scan_pins_the_first_parent_and_uses_only_the_static_scanner(self) -> None:
        with (
            patch.object(fork_semgrep, "output", side_effect=[f"{MERGE} {BASE} {HEAD}", ""]) as read,
            patch.object(fork_semgrep, "run") as run,
        ):
            fork_semgrep.dispatch("scan", ENV)
        self.assertEqual(
            [call.args[0] for call in read.call_args_list],
            [
                ["git", "rev-list", "--parents", "-n", "1", "HEAD"],
                ["git", "ls-tree", "-r", "-z", "--format=%(objectmode)", "HEAD"],
            ],
        )
        self.assertTrue(all("SEMGREP_APP_TOKEN" not in call.kwargs["env"] for call in read.call_args_list))
        run.assert_called_once_with(
            ["semgrep", "ci", "--code", "--supply-chain", "--no-suppress-errors", "--baseline-commit", BASE],
            cwd=SOURCE,
            env=ENV | {"SEMGREP_COMMIT": HEAD, "SEMGREP_PR_ID": "17", "SEMGREP_BRANCH": "refs/pull/17/merge"},
        )

    def test_missing_token_wrong_head_and_nonmerge_never_run_the_scanner(self) -> None:
        for checkout, env in (
            (f"{MERGE} {BASE} {HEAD}", ENV | {"SEMGREP_APP_TOKEN": ""}),
            (f"{MERGE} {BASE} {'d' * 40}", ENV),
            (f"{MERGE} {HEAD}", ENV),
        ):
            with (
                self.subTest(checkout=checkout, token_set=bool(env["SEMGREP_APP_TOKEN"])),
                patch.object(fork_semgrep, "output", return_value=checkout),
                patch.object(fork_semgrep, "run") as run,
            ):
                with self.assertRaises(ToolError):
                    fork_semgrep.scan(PR, SOURCE, env)
                run.assert_not_called()

    def test_symlinks_are_rejected_before_the_scanner_receives_the_token(self) -> None:
        with (
            patch.object(fork_semgrep, "output", side_effect=[f"{MERGE} {BASE} {HEAD}", "100644\x00120000\x00"]),
            patch.object(fork_semgrep, "run") as run,
        ):
            with self.assertRaisesRegex(ToolError, "symbolic links"):
                fork_semgrep.scan(PR, SOURCE, ENV)
            run.assert_not_called()

    def test_only_trusted_main_can_scan_or_publish(self) -> None:
        for change in (
            {"GITHUB_REPOSITORY": "fork/prism3d"},
            {"GITHUB_REF": "refs/pull/17/merge"},
            {"GITHUB_EVENT_NAME": "pull_request"},
            {"PR_NUMBER": "17/../18"},
            {"PR_HEAD": "main"},
        ):
            with self.subTest(change=change), self.assertRaises(ToolError):
                fork_semgrep.dispatch("publish", ENV | change)

    def test_only_a_successful_scan_of_the_current_head_can_pass(self) -> None:
        for current, result, expected in (
            (HEAD, "success", "success"),
            (HEAD, "failure", "failure"),
            (HEAD, "cancelled", "failure"),
            (HEAD, "skipped", "failure"),
            (HEAD, "", "failure"),
            ("d" * 40, "success", None),
            (None, "success", None),
        ):
            with (
                self.subTest(current=current, result=result),
                patch.object(github, "current_head", return_value=current),
                patch.object(github, "publish_check") as publish,
            ):
                fork_semgrep.publish(PR, result)
                if expected:
                    self.assertEqual(publish.call_args.args[:3], (PR, "semgrep/ci", expected))
                else:
                    publish.assert_not_called()

    def test_workflow_separates_untrusted_files_scanner_secret_and_check_writer(self) -> None:
        workflow = load(".github/workflows/semgrep-fork.yml")
        signal = load(".github/workflows/visual-review-request.yml")["name"]
        self.assertEqual(workflow["on"], {"workflow_run": {"workflows": [signal], "types": ["completed"]}})
        self.assertEqual(workflow["permissions"], {})
        scan, publish = (workflow["jobs"][name] for name in ("scan", "publish"))
        self.assertEqual(scan["permissions"], {"contents": "read"})
        self.assertEqual(scan["steps"][1]["with"]["fetch-depth"], 2)
        self.assertFalse(scan["steps"][1]["with"]["persist-credentials"])
        self.assertEqual(scan["steps"][-1]["env"]["SEMGREP_APP_TOKEN"], "${{ secrets.SEMGREP_APP_TOKEN }}")
        self.assertEqual(publish["needs"], ["discover", "scan"])
        self.assertEqual(publish["steps"][0]["with"], {"ref": "${{ github.sha }}", "persist-credentials": False})
        self.assertEqual(publish["steps"][-1]["env"]["SCAN_RESULT"], "${{ needs.scan.result }}")
