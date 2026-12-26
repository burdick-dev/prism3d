import io
import json
import os
import resource
import tarfile
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.coverage import codecov, pr_publish
from tools.ci.coverage.from_rwx import DEFINITION, REPOSITORY, RWX_URL
from tools.ci.visual_review import evidence, github
from tools.ci.visual_review.github import MergeHead, Target
from tools.process import ToolError, output
from tools.workflows import load, step

BASE, MERGE, HEAD = "a" * 40, "b" * 40, "c" * 40
PR = Target(17, HEAD, MERGE, "d" * 32)
REPORT = b"TN:\nSF:apps/printers/web/src/new.ts\nDA:1,1\nLF:1\nLH:1\nend_of_record\n"
RUN_OK = {"Result": "succeeded"}
TASK_OK = RUN_OK | {"FinishedSubStatus": "executed"}


class Publication(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(self.enterContext(TemporaryDirectory()))
        self.env = {
            "GITHUB_REPOSITORY": REPOSITORY,
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_OUTPUT": str(self.root / "output"),
            "RUNNER_TEMP": str(self.root),
            "PR_NUMBER": str(PR.number),
            "PR_HEAD": HEAD,
            "PR_MERGE": MERGE,
            "PR_BASE": BASE,
            "RWX_ACCESS_TOKEN": "read-only",
        }
        self.pull: github.Document = {
            "state": "open",
            "head": {"sha": HEAD, "repo": {"full_name": "external/prism3d"}},
            "base": {"ref": "main"},
            "merge_commit_sha": MERGE,
            "mergeable": True,
        }
        self.commit: github.Document = {"sha": MERGE, "parents": [{"sha": BASE}, {"sha": HEAD}]}
        self.statuses = [
            {
                "state": "success",
                "context": "RWX: Prism3D",
                "target_url": RWX_URL + PR.run_id,
                "creator": {"login": "rwx-integration[bot]"},
            }
        ]
        self.tasks = dict.fromkeys(("selection", "coverage", "coverage-gate"), TASK_OK)
        self.run_status = RUN_OK
        self.merge_receipt = f"{MERGE} {BASE} {HEAD}\n"
        self.selected = 'coverage-owners=["printers-web"]\n'
        self.archive = [("printers-web.lcov", REPORT)]
        self.targeted: list[str] = []
        self.downloaded: list[str] = []
        self.baseline = self.enterContext(patch.object(codecov, "wait_for_baseline"))
        self.enterContext(patch.object(github, "request", self.request))
        self.enterContext(patch.object(github, "listing", return_value=self.statuses))
        self.enterContext(patch.object(evidence, "rwx", self.rwx))
        self.enterContext(patch.object(resource, "setrlimit"))

    def request(self, path: str) -> github.Document:
        return {"pulls/17": self.pull, f"git/commits/{MERGE}": self.commit}[path]

    def rwx(self, *args: str) -> str:
        match args:
            case ("results", PR.run_id, "--json"):
                return json.dumps(
                    {
                        "RunID": PR.run_id,
                        "RepositorySlug": REPOSITORY,
                        "DefinitionPath": DEFINITION,
                        "Trigger": "github.pull_request",
                        "CommitSha": HEAD,
                        "TargetedTaskKeys": self.targeted,
                        "Init": {"pr-number": "17", "head-sha": HEAD, "merge-sha": "refs/pull/17/merge"},
                        "Status": self.run_status,
                        "Tasks": [{"Key": k, "Status": v} for k, v in self.tasks.items()],
                    }
                )
            case ("artifacts", "download", PR.run_id, "--task", "selection", key, "--output", destination):
                self.downloaded.append(key)
                Path(destination).write_text({"selection": self.selected, "merge": self.merge_receipt}[key])
            case ("artifacts", "download", PR.run_id, "--task", "coverage", "owner-reports", "--output", destination):
                self.downloaded.append("owner-reports")
                with tarfile.open(destination, "w:gz") as archive:
                    for name, contents in self.archive:
                        info = tarfile.TarInfo(name)
                        info.size = len(contents)
                        archive.addfile(info, io.BytesIO(contents))
            case _:
                raise AssertionError(args)
        return ""

    def outputs(self) -> dict[str, str]:
        path = Path(self.env["GITHUB_OUTPUT"])
        return dict(line.split("=", 1) for line in path.read_text().splitlines()) if path.exists() else {}

    def test_only_verified_reports_for_the_tested_merge_reach_the_publisher(self) -> None:
        pr_publish.execute("collect", self.env)
        self.assertEqual(self.outputs(), {"merge": MERGE, "base": BASE, "owners": '["printers-web"]'})
        (lcov,) = (self.root / "pr-coverage").iterdir()
        self.assertEqual(lcov.read_bytes(), REPORT)
        self.assertEqual(self.downloaded, ["merge", "selection", "owner-reports"])
        self.assertEqual(self.baseline.call_args.args[1:3], (BASE, REPOSITORY))
        self.assertIn("printers-web", self.baseline.call_args.args[3])
        self.assertIn("host-web", self.baseline.call_args.args[3])

    def test_a_lightweight_run_with_no_selected_coverage_skips_publication(self) -> None:
        self.selected = "coverage-owners=[]\n"
        self.tasks = {"selection": TASK_OK}
        pr_publish.execute("collect", self.env)
        self.assertEqual(self.outputs(), {})
        self.assertEqual(self.downloaded, ["merge", "selection"])
        self.baseline.assert_not_called()

    def test_missing_or_cached_coverage_tasks_are_not_valid_evidence(self) -> None:
        for tasks in (
            {"selection": TASK_OK, "coverage": TASK_OK},
            self.tasks | {"coverage": {"Result": "succeeded", "FinishedSubStatus": "cache-hit"}},
            self.tasks | {"coverage-gate": {"Result": "failed", "FinishedSubStatus": "executed"}},
        ):
            with self.subTest(tasks=tasks), self.assertRaisesRegex(ToolError, "coverage evidence"):
                self.tasks = tasks
                pr_publish.execute("collect", self.env)
        self.assertNotIn("owner-reports", self.downloaded)
        self.assertEqual(self.outputs(), {})

    def test_failed_and_cancelled_runs_cannot_publish(self) -> None:
        for status in ("failed", "cancelled"):
            with self.subTest(status=status), self.assertRaisesRegex(ToolError, "did not succeed"):
                self.run_status = {"Result": status}
                pr_publish.execute("collect", self.env)
        self.assertEqual(self.downloaded, [])
        self.assertEqual(self.outputs(), {})

    def test_pending_or_targeted_latest_run_does_not_fall_back(self) -> None:
        terminal = self.statuses[0]
        self.statuses[:] = [terminal | {"state": "pending"}, terminal]
        with (
            patch.object(pr_publish, "monotonic", side_effect=[0, pr_publish.WAIT_SECONDS]),
            self.assertRaisesRegex(ToolError, "Timed out"),
        ):
            pr_publish.execute("collect", self.env)
        self.statuses[:] = [terminal]
        self.targeted = ["coverage"]
        with (
            patch.object(pr_publish, "monotonic", side_effect=[0, pr_publish.WAIT_SECONDS]),
            self.assertRaisesRegex(ToolError, "Timed out"),
        ):
            pr_publish.execute("collect", self.env)
        self.assertEqual(self.downloaded, [])

    def test_the_non_terminal_request_can_recover_when_rwx_finishes(self) -> None:
        terminal = self.statuses[0]
        self.statuses[0] = terminal | {"state": "pending"}

        def finish(_: float) -> None:
            self.statuses[0] = terminal

        with patch.object(pr_publish, "sleep", side_effect=finish):
            pr_publish.execute("collect", self.env)
        self.assertEqual(self.outputs()["merge"], MERGE)

    def test_same_head_with_a_new_test_merge_cannot_use_old_reports(self) -> None:
        self.merge_receipt = f"{'0' * 40} {BASE} {HEAD}"
        with self.assertRaisesRegex(ToolError, "older merge"):
            pr_publish.execute("collect", self.env)
        self.assertEqual(self.downloaded, ["merge"])

    def test_report_inputs_reject_a_wrong_parent_or_forged_owner_file(self) -> None:
        parents = self.commit["parents"]
        self.commit["parents"] = [{"sha": HEAD}, {"sha": BASE}]
        with self.assertRaisesRegex(ToolError, "coverage evidence"):
            pr_publish.execute("collect", self.env)
        self.commit["parents"] = parents
        self.archive = [("../printers-web.lcov", REPORT)]
        with self.assertRaisesRegex(ToolError, "coverage evidence"):
            pr_publish.execute("collect", self.env)
        self.assertFalse((self.root / "printers-web.lcov").exists())
        self.assertEqual(self.outputs(), {})

    def test_a_missing_report_cannot_trigger_publication(self) -> None:
        self.archive = []
        with self.assertRaisesRegex(ToolError, "coverage evidence"):
            pr_publish.execute("collect", self.env)
        self.assertEqual(self.outputs(), {})
        self.baseline.assert_not_called()

    def test_a_partial_report_cannot_publish_without_the_exact_base(self) -> None:
        self.baseline.side_effect = ToolError("no baseline for the exact first parent")
        with self.assertRaisesRegex(ToolError, "exact first parent"):
            pr_publish.execute("collect", self.env)
        self.assertEqual(self.outputs(), {})

    def test_no_upload_or_notification_if_the_open_pr_changed(self) -> None:
        with patch.object(pr_publish, "index_merge") as index:
            self.pull["merge_commit_sha"] = "0" * 40
            pr_publish.execute("prepare", self.env)
            index.assert_not_called()
            self.assertEqual(self.outputs(), {})
            self.pull["merge_commit_sha"] = MERGE
            pr_publish.execute("prepare", self.env)
            index.assert_called_once_with(MergeHead(17, HEAD, MERGE), self.root / "pr-coverage-tree", self.env)
        self.assertEqual(
            json.loads(self.outputs()["target"]),
            {
                "merge": MERGE,
                "base": BASE,
                "head": HEAD,
                "number": "17",
                "branch": "pr17:main",
                "network": str(self.root / "pr-coverage-tree"),
            },
        )
        Path(self.env["GITHUB_OUTPUT"]).unlink()
        pr_publish.execute("current", self.env)
        self.assertEqual(self.outputs(), {"current": "yes"})
        Path(self.env["GITHUB_OUTPUT"]).unlink()
        self.pull["state"] = "closed"
        pr_publish.execute("current", self.env)
        self.assertEqual(self.outputs(), {})

    def test_untrusted_workflow_cannot_collect_or_prepare(self) -> None:
        for command in ("collect", "prepare", "current"):
            with self.assertRaisesRegex(ToolError, "trusted main"):
                pr_publish.execute(command, self.env | {"GITHUB_REF": "refs/pull/17/merge"})
        self.assertEqual(self.downloaded, [])


class TreeIndex(unittest.TestCase):
    def test_file_network_includes_new_files_without_writing_pr_files(self) -> None:
        root = Path(self.enterContext(TemporaryDirectory()))
        source = root / "source"
        output(["git", "init", "-q", str(source)])
        git = ["git", "-C", str(source)]
        (source / "new.ts").write_text("export const measured = true;\n")
        output([*git, "add", "--", "new.ts"])
        identity = ["-c", "user.name=Test", "-c", "user.email=test@example.org"]
        output([*git, *identity, "commit", "--no-gpg-sign", "-qm", "Source"])
        sha = output([*git, "rev-parse", "HEAD"]).strip()
        output([*git, "update-ref", "refs/pull/17/merge", sha])
        env = dict(os.environ) | {
            "GIT_CONFIG_COUNT": "2",
            "GIT_CONFIG_KEY_0": f"url.file://{source}.insteadOf",
            "GIT_CONFIG_VALUE_0": f"https://github.com/{REPOSITORY}.git",
            "GIT_CONFIG_KEY_1": "uploadpack.allowFilter",
            "GIT_CONFIG_VALUE_1": "true",
        }
        destination = root / "index"
        pr_publish.index_merge(MergeHead(17, HEAD, sha), destination, env)
        self.assertEqual(output(["git", "-C", str(destination), "ls-files"]).splitlines(), ["new.ts"])
        self.assertEqual({path.name for path in destination.iterdir()}, {".git"})
        with self.assertRaisesRegex(ToolError, "Could not index"):
            pr_publish.index_merge(MergeHead(17, HEAD, MERGE), root / "stale", env)


class Workflow(unittest.TestCase):
    def test_rwx_access_and_oidc_are_in_different_trusted_jobs(self) -> None:
        workflow = load(".github/workflows/pr-coverage.yml")
        signal = load(".github/workflows/visual-review-request.yml")
        self.assertEqual(workflow["on"]["workflow_run"], {"workflows": [signal["name"]], "types": ["completed"]})
        self.assertNotIn("pull_request", workflow["on"])
        jobs = workflow["jobs"]
        self.assertEqual(workflow["permissions"], {})
        self.assertEqual(jobs["collect"]["environment"], "main-coverage")
        self.assertNotIn("id-token", jobs["collect"]["permissions"])
        self.assertNotIn("environment", jobs["publish"])
        self.assertEqual(jobs["publish"]["permissions"]["id-token"], "write")
        for job in jobs.values():
            self.assertEqual(job["steps"][0]["with"], {"ref": "${{ github.sha }}", "persist-credentials": False})
        download = step(jobs["publish"], name="Read validated LCOV from this workflow run")
        self.assertEqual(download["with"]["digest-mismatch"], "error")
        self.assertEqual(download["with"]["name"], "pr-coverage-${{ needs.collect.outputs.merge }}")
        self.assertNotIn("run-id", download["with"])
