import hashlib
import io
import json
import shutil
import subprocess
import tarfile
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any
from unittest.mock import patch

from tools.ci.coverage import from_rwx
from tools.ci.coverage.owners import read_owners
from tools.process import ToolError

SHA = "a" * 40
RUN = "b" * 32


def success() -> dict[str, Any]:
    status = {"Result": "succeeded", "FinishedSubStatus": "executed"}
    return {
        "RunID": RUN,
        "RepositorySlug": "prism3d-app/prism3d",
        "Branch": "main",
        "DefinitionPath": ".rwx/benchmark.yml",
        "Trigger": "github.push",
        "CommitSha": SHA,
        "Init": {"pr-number": "main", "merge-sha": SHA, "head-sha": SHA},
        "Status": {"Result": "succeeded"},
        "Tasks": [{"Key": "main-coverage", "Status": status}],
    }


class MainPush(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(self.enterContext(TemporaryDirectory()))
        self.env = {
            "GITHUB_ACTIONS": "true",
            "GITHUB_REPOSITORY": "prism3d-app/prism3d",
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_REF": "refs/heads/main",
            "GITHUB_SHA": SHA,
            "RWX_ACCESS_TOKEN": "fixture",
            "RUNNER_TEMP": str(self.root),
        }
        self.checkout = self.enterContext(patch.object(from_rwx, "output", return_value=SHA))
        self.cli = self.enterContext(patch.object(from_rwx, "run"))
        self.pause = self.enterContext(patch("tools.ci.coverage.from_rwx.time.sleep"))
        self.owners = read_owners()
        self.enterContext(patch("tools.ci.coverage.rwx.owners_at", return_value=self.owners))
        self.archive = self.root / "reports.tar"
        self.files = {"commit": f"{SHA}\n".encode()}
        for flag, owner in self.owners.items():
            suffix = "rs" if owner.language == "rust" else "ts"
            self.files[f"reports/{flag}.lcov"] = f"SF:{owner.roots[0]}file.{suffix}\nDA:1,1\nend_of_record\n".encode()
        self.files["checksums"] = "".join(
            f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in sorted(self.files.items())
        ).encode()

    def bundle(self) -> None:
        with tarfile.open(self.archive, "w") as archive:
            for name, data in self.files.items():
                entry = tarfile.TarInfo("./" + name)
                entry.size = len(data)
                archive.addfile(entry, io.BytesIO(data))

    def test_only_the_actual_main_push_can_request_an_artifact(self) -> None:
        for key, value in (
            ("GITHUB_EVENT_NAME", "pull_request"),
            ("GITHUB_EVENT_NAME", "workflow_dispatch"),
            ("GITHUB_REF", "refs/heads/topic"),
            ("GITHUB_REPOSITORY", "fork/prism3d"),
            ("GITHUB_SHA", ""),
            ("RWX_ACCESS_TOKEN", ""),
        ):
            with self.subTest(key=key, value=value), self.assertRaises(ToolError):
                from_rwx.collect({**self.env, key: value})
        self.checkout.return_value = "f" * 40
        with self.assertRaises(ToolError):
            from_rwx.collect(self.env)
        self.cli.assert_not_called()

    def test_never_use_a_pr_baseline_manual_run_failed_or_stale_result(self) -> None:
        task = success()["Tasks"][0]
        for key, value in (
            ("Trigger", "github.pull_request"),
            ("Trigger", "cli"),
            ("RepositorySlug", "fork/prism3d"),
            ("Branch", "other"),
            ("DefinitionPath", ".rwx/other.yml"),
            ("CommitSha", "f" * 40),
            ("Init", {"pr-number": "123", "head-sha": SHA, "merge-sha": SHA}),
            ("Init", {"pr-number": "main", "head-sha": SHA, "merge-sha": "f" * 40}),
            ("RunID", "--all"),
            ("TargetedTaskKeys", ["main-coverage"]),
            ("Status", {"Result": "failed"}),
            ("Tasks", []),
            ("Tasks", [task, task]),
            ("Tasks", [{**task, "Status": {"Result": "failed"}}]),
            ("Tasks", [{**task, "Status": {"Result": "succeeded", "FinishedSubStatus": "cache_hit"}}]),
        ):
            with self.subTest(key=key, value=value), self.assertRaises(ToolError):
                from_rwx.verified_run(json.dumps({**success(), key: value}), SHA)

    def download(self, args: list[str], **kwargs: bool) -> subprocess.CompletedProcess[str]:
        self.assertEqual(kwargs, {"capture": True, "check": False})
        if args[1] == "results":
            return subprocess.CompletedProcess(args, 0, json.dumps(success()), "")
        shutil.copyfile(self.archive, args[-1])
        return subprocess.CompletedProcess(args, 0, "", "")

    def test_delayed_push_uses_exact_run_task_and_all_verified_reports(self) -> None:
        self.bundle()

        def cli(args: list[str], **kwargs: bool) -> subprocess.CompletedProcess[str]:
            if self.cli.call_count == 1:
                return subprocess.CompletedProcess(args, 1, "", "Error: no run found for the commit")
            return self.download(args, **kwargs)

        self.cli.side_effect = cli
        from_rwx.collect(self.env)
        calls = [call.args[0] for call in self.cli.call_args_list]
        self.pause.assert_called_once()
        self.assertEqual(len(calls), 3)
        self.assertEqual(calls[0], calls[1])
        for flag, value in (("--repo", "prism3d-app/prism3d"), ("--branch", "main"), ("--commit", SHA)):
            self.assertEqual(calls[1][calls[1].index(flag) + 1], value)
        self.assertIn("--wait", calls[1])
        self.assertEqual(
            calls[2][:-1], ["rwx", "artifacts", "download", RUN, "owner-reports", "--task", "main-coverage", "--output"]
        )
        for name, data in self.files.items():
            self.assertEqual((self.root / "baseline" / name).read_bytes(), data)

    def test_missing_run_has_a_deadline_and_auth_errors_are_not_retried_or_logged(self) -> None:
        for reason, count in (("no run found", from_rwx.DISCOVERY_ATTEMPTS), ("access denied", 1)):
            self.cli.reset_mock()
            self.cli.return_value = subprocess.CompletedProcess([], 1, "", f"{reason}: sensitive detail")
            with self.assertRaises(ToolError) as error:
                from_rwx.collect(self.env)
            self.assertNotIn("sensitive detail", str(error.exception))
            self.assertEqual(self.cli.call_count, count)

    def test_download_failure_does_not_reuse_files_on_disk(self) -> None:
        self.cli.side_effect = [
            subprocess.CompletedProcess([], 0, json.dumps(success()), ""),
            subprocess.CompletedProcess([], 1, "", "sensitive detail"),
        ]
        with self.assertRaisesRegex(ToolError, "Could not download"):
            from_rwx.collect(self.env)
        self.assertFalse((self.root / "baseline").exists())

    def test_reject_wrong_commit_bad_checksum_or_incomplete_reports(self) -> None:
        self.cli.side_effect = self.download
        for name in ("commit", "checksums", "reports/host-web.lcov"):
            with self.subTest(name=name), patch.dict(self.files):
                if name == "commit":
                    self.files[name] = b"b" * 40 + b"\n"
                elif name == "checksums":
                    self.files[name] = b"wrong"
                else:
                    del self.files[name]
                self.bundle()
                with self.assertRaises(ToolError):
                    from_rwx.collect(self.env)
                shutil.rmtree(self.root / "baseline")

    def test_archive_paths_links_and_duplicates_never_escape_or_replace_files(self) -> None:
        for number, (name, kind) in enumerate(
            [("../outside", tarfile.REGTYPE), ("commit", tarfile.REGTYPE), ("reports/link", tarfile.SYMTYPE)]
        ):
            with self.subTest(name=name):
                self.bundle()
                with tarfile.open(self.archive, "a") as archive:
                    entry = tarfile.TarInfo(name)
                    entry.type = kind
                    entry.linkname = "../outside"
                    archive.addfile(entry)
                with self.assertRaises(ToolError):
                    from_rwx.unpack(self.archive, self.root / str(number))
                self.assertFalse((self.root / "outside").exists())
