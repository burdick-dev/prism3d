"""Exercise suite selection and coverage on a depth-two GitHub-style PR merge checkout."""

import os
import unittest
from contextlib import chdir, redirect_stderr
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.changes import main as select_suites
from tools.ci.coverage.codecov import check
from tools.ci.coverage.file_floors import FileFailure, FileFloorsError, Totals
from tools.ci.coverage.tests.codecov_test import LATER, PATH, SINCE, commit_report
from tools.ci.pr_merge import MergeCheckoutError
from tools.process import ROOT, output, run


class PullRequestMerge(unittest.TestCase):
    def setUp(self) -> None:
        temporary = TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.source = self.root / "source"
        self.source.mkdir()
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "Test")
        self.git("config", "user.email", "test@example.com")
        (self.source / PATH).parent.mkdir(parents=True)
        (self.source / PATH).write_text("export const count = 1;\n", encoding="utf-8")
        (self.source / "codecov.yml").write_bytes((ROOT / "codecov.yml").read_bytes())
        stale = self.commit("Event base")
        self.git("switch", "-qc", "pr")
        (self.source / PATH).write_text("export const count = 2;\n", encoding="utf-8")
        head = self.commit("PR modifies web source")
        self.git("switch", "-q", "main")
        rust = self.source / "crates/example/src/lib.rs"
        rust.parent.mkdir(parents=True)
        rust.write_text("pub const BASE_ONLY: u32 = 1;\n", encoding="utf-8")
        self.base = self.commit("Main advances after the PR event")
        self.git("switch", "-qc", "merge")
        self.git("merge", "--no-ff", "--no-gpg-sign", "-qm", "Synthetic PR merge", "pr")
        self.checkout = self.clone_merge(depth=2)
        self.env = {
            "BASE": stale,
            "BASE_SHA": stale,
            "GITHUB_SHA": self.git("rev-parse", "HEAD"),
            "HEAD_SHA": head,
            "GITHUB_REPOSITORY": "owner/repo",
            "GITHUB_OUTPUT": str(self.root / "outputs"),
            "GH_TOKEN": "unused-test-token",
            "SINCE": SINCE,
        }

    def git(self, *args: str) -> str:
        return output(["git", *args], cwd=self.source).strip()

    def commit(self, message: str) -> str:
        self.git("add", ".")
        self.git("commit", "--no-gpg-sign", "-qm", message)
        return self.git("rev-parse", "HEAD")

    def clone_merge(self, depth: int) -> Path:
        checkout = self.root / f"depth-{depth}"
        output(["git", "clone", "--quiet", f"--depth={depth}", "--branch=merge", self.source.as_uri(), checkout])
        return checkout

    def test_suite_selection_ignores_base_only_changes_in_a_shallow_merge(self) -> None:
        missing = run(["git", "cat-file", "-e", self.env["BASE"]], cwd=self.checkout, capture=True, check=False)
        self.assertNotEqual(missing.returncode, 0)
        with chdir(self.checkout), patch.dict(os.environ, self.env):
            self.assertEqual(select_suites([]), 0)
        outputs = Path(self.env["GITHUB_OUTPUT"]).read_text(encoding="utf-8").splitlines()
        self.assertEqual(
            dict(line.split("=", 1) for line in outputs),
            {
                "rust": "false",
                "web": "true",
                "browser-apps": '["filament","printers","production","projects","settings"]',
            },
        )

    def test_whole_file_floor_enforces_the_actual_merge_baseline_on_only_the_pr_files(self) -> None:
        head = self.env["HEAD_SHA"]
        github = f"https://api.github.com/repos/owner/repo/commits/{head}"
        commits = "https://api.codecov.io/api/v2/github/owner/repos/repo/commits"
        patch_check = {
            "name": "codecov/patch",
            "app": {"id": 254},
            "status": "completed",
            "conclusion": "success",
            "completed_at": LATER,
        }
        answers = {
            f"{github}/check-runs?app_id=254&per_page=100": {"check_runs": [patch_check]},
            f"{github}/statuses?per_page=100": [],
            f"{commits}/{head}/": commit_report(head, 9500, [(PATH, 93)]),
            f"{commits}/{self.base}/": commit_report(self.base, 9500, [(PATH, 94)]),
        }

        def fetch(url: str, _token: str | None) -> object:
            return answers[url]

        with chdir(self.checkout):
            with self.assertRaises(FileFloorsError) as raised:
                check(["verdict"], self.env, fetch)
            self.assertEqual(raised.exception.count, 1)
            self.assertEqual(raised.exception.failures, (FileFailure(PATH, Totals(93, 100), Totals(94, 100)),))
            answers[f"{commits}/{head}/"] = commit_report(head, 9500, [(PATH, 94)])
            check(["verdict"], self.env, fetch)

    def test_a_missing_or_mismatched_merge_fails_before_writing_selection_or_polling_codecov(self) -> None:
        cases = (
            ("depth one", self.clone_merge(depth=1), self.env),
            ("wrong checkout", self.checkout, {**self.env, "GITHUB_SHA": self.env["HEAD_SHA"]}),
            ("wrong PR head", self.checkout, {**self.env, "HEAD_SHA": self.base}),
            ("missing expected merge", self.checkout, {**self.env, "GITHUB_SHA": ""}),
        )

        def fetch(url: str, _token: str | None) -> object:
            self.fail(f"Unexpected coverage request for {url}")

        for case, checkout, env in cases:
            with self.subTest(case=case), chdir(checkout), patch.dict(os.environ, env), redirect_stderr(StringIO()):
                self.assertEqual(select_suites([]), 1)
                self.assertFalse(Path(env["GITHUB_OUTPUT"]).exists())
                with self.assertRaises(MergeCheckoutError):
                    check(["verdict"], env, fetch)
