import unittest
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci import fork_semgrep
from tools.ci.fork_semgrep import Rejection, ScanRejectionError
from tools.ci.visual_review import github
from tools.ci.visual_review.github import MergeHead, PullHead
from tools.workflows import load

HEAD = "a" * 40
BASE = "b" * 40
MERGE = "c" * 40
PR = PullHead(17, HEAD)
TESTED = MergeHead(PR.number, HEAD, MERGE)
SOURCE = Path("fork-source")
ENV = {
    "GITHUB_REPOSITORY": "prism3d-app/prism3d",
    "GITHUB_REF": "refs/heads/main",
    "GITHUB_EVENT_NAME": "workflow_run",
    "PR_NUMBER": "17",
    "PR_HEAD": HEAD,
    "SEMGREP_APP_TOKEN": "test-app-token",
}


class ForkSemgrep(unittest.TestCase):
    def test_scan_pins_the_first_parent_and_uses_only_the_static_scanner(self) -> None:
        outputs = Path(self.enterContext(TemporaryDirectory())) / "output"
        env = ENV | {"GITHUB_OUTPUT": str(outputs)}
        with (
            patch.object(fork_semgrep, "output", side_effect=[f"{MERGE} {BASE} {HEAD}", ""]) as read,
            patch.object(fork_semgrep, "run") as run,
        ):
            fork_semgrep.dispatch("scan", env)
        self.assertEqual(dict(line.split("=") for line in outputs.read_text().splitlines()), {"merge": MERGE})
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
            env=env | {"SEMGREP_COMMIT": HEAD, "SEMGREP_PR_ID": "17", "SEMGREP_BRANCH": "refs/pull/17/merge"},
        )

    def test_fetch_does_not_use_a_workflow_token_or_the_fork_remote(self) -> None:
        with TemporaryDirectory() as directory, patch.object(fork_semgrep, "run") as run:
            source = Path(directory) / "source"
            fork_semgrep.fetch(PR, source)
        self.assertEqual(
            [call.args[0] for call in run.call_args_list],
            [
                ["git", "init", "--quiet"],
                [
                    "git",
                    "fetch",
                    "--depth=2",
                    "--no-tags",
                    "https://github.com/prism3d-app/prism3d.git",
                    "refs/pull/17/merge",
                ],
                ["git", "checkout", "--detach", "FETCH_HEAD"],
            ],
        )

    def test_missing_token_wrong_head_and_nonmerge_never_run_the_scanner(self) -> None:
        for checkout, env, reason in (
            (f"{MERGE} {BASE} {HEAD}", ENV | {"SEMGREP_APP_TOKEN": ""}, Rejection.TOKEN),
            (f"{MERGE} {BASE} {'d' * 40}", ENV, Rejection.CHECKOUT),
            (f"{MERGE} {HEAD}", ENV, Rejection.CHECKOUT),
        ):
            with (
                self.subTest(checkout=checkout, token_set=bool(env["SEMGREP_APP_TOKEN"])),
                patch.object(fork_semgrep, "output", return_value=checkout),
                patch.object(fork_semgrep, "run") as run,
            ):
                output_file = Path(self.enterContext(TemporaryDirectory())) / "output"
                with self.assertRaises(ScanRejectionError) as error:
                    fork_semgrep.scan(PR, SOURCE, env | {"GITHUB_OUTPUT": str(output_file)})
                self.assertEqual(error.exception.reason, reason)
                if reason == Rejection.TOKEN:
                    values = dict(line.split("=") for line in output_file.read_text().splitlines())
                    self.assertEqual(values, {"merge": MERGE})
                else:
                    self.assertFalse(output_file.exists())
                run.assert_not_called()

    def test_symlinks_are_rejected_before_the_scanner_receives_the_token(self) -> None:
        output_file = Path(self.enterContext(TemporaryDirectory())) / "output"
        with (
            patch.object(fork_semgrep, "output", side_effect=[f"{MERGE} {BASE} {HEAD}", "100644\x00120000\x00"]),
            patch.object(fork_semgrep, "run") as run,
        ):
            with self.assertRaises(ScanRejectionError) as error:
                fork_semgrep.scan(PR, SOURCE, ENV | {"GITHUB_OUTPUT": str(output_file)})
            self.assertEqual(error.exception.reason, Rejection.SYMLINK)
            self.assertEqual(dict(line.split("=") for line in output_file.read_text().splitlines()), {"merge": MERGE})
            run.assert_not_called()

    def test_only_trusted_main_can_scan_or_publish(self) -> None:
        for change, reason in (
            ({"GITHUB_REPOSITORY": "fork/prism3d"}, Rejection.CONTEXT),
            ({"GITHUB_REF": "refs/pull/17/merge"}, Rejection.CONTEXT),
            ({"GITHUB_EVENT_NAME": "pull_request"}, Rejection.CONTEXT),
            ({"PR_NUMBER": "17/../18"}, Rejection.TARGET),
            ({"PR_HEAD": "main"}, Rejection.TARGET),
            ({"PR_MERGE": "main"}, Rejection.MERGE),
        ):
            with self.subTest(change=change):
                with self.assertRaises(ScanRejectionError) as error:
                    fork_semgrep.dispatch("publish", ENV | change)
                self.assertEqual(error.exception.reason, reason)

    def test_only_a_successful_scan_of_the_current_merge_can_pass(self) -> None:
        for current, result, expected in (
            (TESTED, "success", "success"),
            (TESTED, "failure", "failure"),
            (TESTED, "cancelled", "failure"),
            (TESTED, "skipped", "failure"),
            (TESTED, "", "failure"),
            (replace(TESTED, head="d" * 40), "success", None),
            (replace(TESTED, merge="d" * 40), "success", None),
            (None, "success", None),
        ):
            with (
                self.subTest(current=current, result=result),
                patch.object(github, "current_merge", return_value=current),
                patch.object(github, "publish_check") as publish,
            ):
                fork_semgrep.publish(TESTED, result)
                if expected:
                    self.assertEqual(publish.call_args.args[:3], (TESTED, "semgrep/ci", expected))
                else:
                    publish.assert_not_called()

    def test_workflow_separates_untrusted_files_scanner_secret_and_check_writer(self) -> None:
        workflow = load(".github/workflows/semgrep-fork.yml")
        signal = load(".github/workflows/visual-review-request.yml")["name"]
        self.assertEqual(workflow["on"], {"workflow_run": {"workflows": [signal], "types": ["completed"]}})
        self.assertEqual(workflow["permissions"], {})
        scan, publish = (workflow["jobs"][name] for name in ("scan", "publish"))
        self.assertEqual(scan["permissions"], {"contents": "read"})
        self.assertEqual(scan["steps"][0]["with"], {"ref": "${{ github.sha }}", "persist-credentials": False})
        self.assertNotIn("uses", scan["steps"][1])
        self.assertNotIn("SEMGREP_APP_TOKEN", scan["steps"][1]["env"])
        self.assertEqual(scan["outputs"]["merge"], "${{ steps.scan.outputs.merge }}")
        self.assertEqual(scan["steps"][-1]["env"]["SEMGREP_APP_TOKEN"], "${{ secrets.SEMGREP_APP_TOKEN }}")
        self.assertEqual(publish["needs"], ["discover", "scan"])
        self.assertEqual(publish["steps"][0]["with"], {"ref": "${{ github.sha }}", "persist-credentials": False})
        self.assertEqual(publish["steps"][-1]["env"]["PR_MERGE"], "${{ needs.scan.outputs.merge }}")
        self.assertEqual(publish["steps"][-1]["env"]["SCAN_RESULT"], "${{ needs.scan.result }}")
