"""Exercise suite selection and coverage on a depth-two GitHub-style PR merge checkout."""

import json
import os
import unittest
from contextlib import chdir, redirect_stderr
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.changes import SERVICES, Selection
from tools.ci.changes import main as select_suites
from tools.ci.coverage.codecov import Upload, check
from tools.ci.coverage.file_floors import FileFailure, FileFloorsError, Totals
from tools.ci.coverage.owners import read_owners
from tools.ci.coverage.tests.codecov_test import LATER, SINCE, Clock, commit_report, upload_page
from tools.ci.pr_merge import MergeCheckoutError
from tools.ci.rwx import generate
from tools.process import ROOT, ToolError, output, run
from tools.workflows import load

PATH = "apps/settings/web/src/view.ts"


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
            "GITHUB_RUN_ID": "123",
            "GITHUB_RUN_ATTEMPT": "2",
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

    def clone_merge(self, depth: int, branch: str = "merge") -> Path:
        checkout = self.root / f"{branch}-{depth}"
        output(["git", "clone", "--quiet", f"--depth={depth}", f"--branch={branch}", self.source.as_uri(), checkout])
        return checkout

    def read_outputs(self) -> dict[str, str]:
        outputs = Path(self.env["GITHUB_OUTPUT"]).read_text(encoding="utf-8").splitlines()
        return dict(line.split("=", 1) for line in outputs)

    def test_suite_selection_ignores_base_only_changes_in_a_shallow_merge(self) -> None:
        missing = run(["git", "cat-file", "-e", self.env["BASE"]], cwd=self.checkout, capture=True, check=False)
        self.assertNotEqual(missing.returncode, 0)
        with chdir(self.checkout), patch.dict(os.environ, self.env):
            self.assertEqual(select_suites([]), 0)
        self.assertEqual(
            self.read_outputs(),
            Selection(
                web=frozenset({"settings"}),
                browser=frozenset({"settings"}),
                composed=("sqlite", "postgres"),
                checks=frozenset({"source"}),
            ).outputs(),
        )

    def test_both_providers_collect_only_printers_and_its_peers_without_contacting_codecov(self) -> None:
        path = "apps/printers/service/src/printers/history.rs"
        self.git("switch", "-qc", "printers", self.base)
        self.write_source(path)
        head = self.commit("Private Printers source")
        checkout, env = self.merge_checkout("printers", head)
        with (
            chdir(checkout),
            patch.dict(os.environ, env),
            patch("urllib.request.urlopen", side_effect=AssertionError("selection used the network")),
        ):
            self.assertEqual(select_suites([]), 0)
            actions = self.read_outputs()
            Path(env["GITHUB_OUTPUT"]).unlink()
            generate({**env, "RWX_VALUES": str(self.root), "RWX_DYNAMIC_TASKS": str(self.root)})
            self.assertEqual(self.read_outputs(), actions)
        plan = {key: json.loads(value) for key, value in actions.items()}
        self.assertEqual(plan["service-owners"], ["printers"])
        self.assertEqual(plan["rust-lint"], ["printers", "prism3d"])
        self.assertEqual(plan["rust-lanes"], ["filament-machines", "printers", "prism3d"])
        self.assertEqual(plan["coverage-owners"], ["printers-service"])
        self.assertEqual(plan["web-owners"], [])
        self.assertEqual(plan["browser-apps"], ["printers"])
        self.assertEqual(plan["composed-backends"], ["sqlite", "postgres"])
        self.assertEqual(plan["standalone-owners"], ["printers"])
        self.assertCountEqual(
            plan["e2e-suites"],
            ["printers-sqlite", "printers-postgres", "composed-sqlite", "composed-postgres", "screenshots"],
        )

    def test_partial_publication_waits_for_all_flags_on_the_first_parent_not_the_event_base(self) -> None:
        uploads = [Upload("uploaded", "merged", (flag,), f"321-1-{flag}") for flag in read_owners()]
        clock = Clock()
        base = f"https://api.codecov.io/api/v2/github/owner/repos/repo/commits/{self.base}/"

        def fetch(url: str, token: str | None) -> object:
            self.assertIsNone(token)
            self.assertEqual(url, base + "uploads/?page_size=100")
            return upload_page(*(uploads if clock.now >= 20 else uploads[:-1]))

        with chdir(self.checkout), patch("tools.ci.coverage.codecov.wait_for", clock.wait):
            check(["guard"], {**self.env, "COVERAGE_OWNERS": '["settings-web"]'}, fetch)
        self.assertEqual(clock.now, 20)

    def test_full_reports_need_no_carryforward_but_an_omitted_changed_owner_blocks_before_waiting(self) -> None:
        def fetch(url: str, _token: str | None) -> object:
            self.fail(f"Unexpected coverage request for {url}")

        with chdir(self.checkout):
            check(["guard"], {**self.env, "COVERAGE_OWNERS": "all"}, fetch)
            with self.assertRaises(ToolError):
                check(["guard"], {**self.env, "COVERAGE_OWNERS": '["projects-web"]'}, fetch)

    def write_source(self, path: str, text: str = "pub const CANDIDATE: u32 = 1;\n") -> None:
        changed = self.source / path
        changed.parent.mkdir(parents=True, exist_ok=True)
        changed.write_text(text)

    def merge_checkout(self, name: str, head: str) -> tuple[Path, dict[str, str]]:
        self.git("switch", "-qc", f"merge-{name}", self.base)
        self.git("merge", "--no-ff", "--no-gpg-sign", "-qm", "Tested merge", name)
        return self.clone_merge(depth=2, branch=f"merge-{name}"), {
            **self.env,
            "GITHUB_SHA": self.git("rev-parse", "HEAD"),
            "HEAD_SHA": head,
        }

    def test_rwx_checks_the_requested_merge_and_exports_only_selected_lanes(self) -> None:
        workflow = load(".rwx/benchmark.yml")
        self.assertEqual(set(workflow["on"]), {"cli", "github"})
        self.assertEqual(set(workflow["on"]["github"]), {"pull_request", "push"})
        tasks = {task["key"]: task for task in workflow["tasks"]}
        self.assertIs(tasks["selection"]["cache"], False)
        self.git("switch", "-qc", "pilot", self.base)
        self.write_source(".rwx/benchmark.yml", "# Edit only the shadow workflow\n")
        _, env = self.merge_checkout("pilot", self.commit("Update pilot"))
        self.git("update-ref", "refs/pull/1/merge", env["GITHUB_SHA"])
        checkout = self.root / "rwx"
        checkout.mkdir()
        artifacts = self.root / "artifacts"
        values = self.root / "values"
        dynamic = self.root / "dynamic"
        artifacts.mkdir()
        values.mkdir()
        dynamic.mkdir()
        # Exercise the real checkout and selector against a local remote, with no network access.
        settings = {
            **os.environ,
            **env,
            "PYTHONPATH": str(ROOT),
            "MERGE_REF": "refs/pull/1/merge",
            "RWX_ARTIFACTS": str(artifacts),
            "RWX_VALUES": str(values),
            "RWX_DYNAMIC_TASKS": str(dynamic),
            "GIT_ALLOW_PROTOCOL": "file",
            "GIT_CONFIG_COUNT": "1",
            "GIT_CONFIG_KEY_0": f"url.{self.source.as_uri()}.insteadOf",
            "GIT_CONFIG_VALUE_0": "https://github.com/burdick-dev/prism3d.git",
        }
        script = ["bash", "-e", "-c", tasks["selection"]["run"]]
        run(script, cwd=checkout, env=settings, capture=True)
        self.assertEqual((artifacts / "merge").read_text().split(), [env["GITHUB_SHA"], self.base, env["HEAD_SHA"]])
        self.assertEqual((values / "web").read_text(), "no")
        self.assertEqual((values / "instrument").read_text(), "no")
        self.assertEqual([task["key"] for task in json.loads((dynamic / "checks.yml").read_text())], ["scripts"])
        self.assertIn('checks=["python"]', (artifacts / "selection").read_text().splitlines())
        wrong_head = run(script, cwd=checkout, env={**settings, "HEAD_SHA": self.base}, capture=True, check=False)
        self.assertNotEqual(wrong_head.returncode, 0)

    def test_pr_and_main_use_identical_baseline_jobs_on_the_real_first_parent(self) -> None:
        settings = {**self.env, "RWX_VALUES": str(self.root), "RWX_DYNAMIC_TASKS": str(self.root)}
        checks = self.root / "checks.yml"
        with chdir(self.checkout):
            generate(settings)
            pr = {task["key"]: task for task in json.loads(checks.read_text())}
            self.assertEqual(pr["coverage"]["use"], ["selection"])
            self.assertEqual(pr["main-coverage"]["use"], ["main-source", "rust-tools"])
            self.assertEqual(pr["main-web-dependencies"]["use"], ["main-source", "bun"])
            self.assertEqual(pr["main-rust-host"]["use"], ["main-source", "rust-tools"])
            self.assertEqual(pr["main-web-settings"]["use"], ["main-web-dependencies"])
            self.assertEqual(pr["main-web-help"]["use"], ["main-web-dependencies"])
            self.assertIn("WEB_HELP", pr["main-coverage"]["env"])
            self.assertEqual((self.root / "instrument").read_text(), "yes")
            source = pr["main-source"]
            run(["bash", "-ec", source["run"]], env={**os.environ, **settings, **source["env"]}, capture=True)
            self.assertEqual(output(["git", "rev-parse", "HEAD"]).strip(), self.base)
            self.assertEqual(Path(PATH).read_text(), "export const count = 1;\n")
            push = {**settings, "PR_NUMBER": "main"}
            with self.assertRaises(ToolError):
                generate(push)
            generate({**push, "HEAD_SHA": self.base, "GITHUB_SHA": self.base})
            main = {task["key"]: task for task in json.loads(checks.read_text())}
            self.assertEqual(main, {key: task for key, task in pr.items() if key.startswith("main-")})
            self.assertEqual(len([key for key in main if key.startswith("main-rust-")]), len(SERVICES) + 1)

    def test_new_web_owner_is_built_and_packed_only_on_the_tested_merge(self) -> None:
        self.git("switch", "-q", "main")
        config = json.loads(output(["yq", "-o=json", ".", ROOT / "codecov.yml"]))
        del config["flags"]["help-web"]
        self.write_source("codecov.yml", json.dumps(config))
        self.base = self.commit("Main before Help")
        self.git("switch", "-qc", "help")
        self.write_source("codecov.yml", (ROOT / "codecov.yml").read_text())
        self.write_source("apps/help/web/src/page.ts", "export const count = 1;\n")
        checkout, env = self.merge_checkout("help", self.commit("Add Help"))
        with chdir(checkout):
            generate({**env, "RWX_VALUES": str(self.root), "RWX_DYNAMIC_TASKS": str(self.root)})
        tasks = {task["key"]: task for task in json.loads((self.root / "checks.yml").read_text())}
        self.assertIn("apps/help/web", tasks["web-help"]["filter"])
        self.assertIn("WEB_HELP", tasks["coverage"]["env"])
        self.assertNotIn("main-web-help", tasks)
        self.assertNotIn("WEB_HELP", tasks["main-coverage"]["env"])
        self.assertIn("WEB_SETTINGS", tasks["main-coverage"]["env"])

    def test_docs_only_selects_only_the_docs_check_without_asking_codecov_for_the_exact_base(self) -> None:
        self.git("switch", "-qc", "docs", self.base)
        self.write_source("docs/guides/filament-standalone.md", "# Filament deployment\n")
        checkout, env = self.merge_checkout("docs", self.commit("Edit the guide"))
        with chdir(checkout), patch.dict(os.environ, env):
            self.assertEqual(select_suites([]), 0)
        self.assertEqual(self.read_outputs(), Selection(checks=frozenset({"docs"})).outputs())

    def test_rust_cache_action_with_docs_and_tooling_tests_only_needs_rust_producers(self) -> None:
        self.git("switch", "-qc", "rust-cache", self.base)
        self.write_source(".github/actions/setup-rust-coverage/action.yml", "name: Set up Rust coverage\n")
        self.write_source("tools/ci/tests/workflow_test.py", "# Validate the action\n")
        self.write_source("docs/development/ci.md", "# Coverage setup\n")
        checkout, env = self.merge_checkout("rust-cache", self.commit("Isolate the Rust cache"))
        with chdir(checkout), patch.dict(os.environ, env):
            self.assertEqual(select_suites([]), 0)
        expected = Selection(service=SERVICES, checks=frozenset({"docs", "python", "workflows"}))
        self.assertEqual(self.read_outputs(), expected.outputs())

    def test_rename_keeps_both_owners_even_when_the_last_commit_changes_only_docs(self) -> None:
        self.git("switch", "-q", "main")
        old = "apps/printers/web/src/moved.ts"
        new = "apps/projects/web/src/moved.ts"
        self.write_source(old, "export const moved = true;\n")
        (self.source / new).parent.mkdir(parents=True)
        self.base = self.commit("Add the file being moved")
        self.git("switch", "-qc", "rename")
        self.git("mv", old, new)
        self.commit("Move a component to another owner")
        self.write_source("README.md", "# Final docs edit\n")
        checkout, env = self.merge_checkout("rename", self.commit("Only documentation in the last commit"))
        with chdir(checkout), patch.dict(os.environ, env):
            self.assertEqual(select_suites([]), 0)
        self.assertEqual(json.loads(self.read_outputs()["web-owners"]), ["printers", "projects"])

    def test_contract_and_shared_diffs_produce_different_real_tested_merge_plans(self) -> None:
        for name, path, services, browsers in (
            (
                "contract",
                "crates/contracts/src/machines/usage_v1.rs",
                ["filament", "printers", "shared"],
                ["filament", "printers"],
            ),
            (
                "shared",
                "shared/http/src/lib.rs",
                ["filament", "host", "printers", "shared"],
                [],
            ),
        ):
            with self.subTest(path=path):
                self.git("switch", "-qc", name, self.base)
                self.write_source(path)
                head = self.commit(f"Candidate {name}")
                checkout, env = self.merge_checkout(name, head)
                with chdir(checkout), patch.dict(os.environ, env):
                    self.assertEqual(select_suites([]), 0)
                actual = self.read_outputs()
                self.assertEqual(json.loads(actual["service-owners"]), services)
                self.assertEqual(json.loads(actual["browser-apps"]), browsers)
                self.assertEqual(json.loads(actual["composed-backends"]), ["sqlite", "postgres"])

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
