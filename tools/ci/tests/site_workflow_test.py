"""Exercise site release guards and run the actual steps with local, non-network clients."""

import os
import re
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.process import output, run
from tools.workflows import load, step

REPOSITORY = "burdick-dev/prism3d"


def term_matches(term: str, context: dict[str, str]) -> bool:
    """The release guards use only simple equalities and boolean fields."""
    match = re.fullmatch(r"([\w.]+)(?: == '([^']+)')?", term)
    if match is None:
        raise AssertionError(term)
    return context[match[1]] == (match[2] or "true")


def selected(condition: str, context: dict[str, str]) -> bool:
    return all(
        any(term_matches(term, context) for term in clause.strip("()").split(" || "))
        for clause in condition.split(" && ")
    )


class SiteWorkflow(unittest.TestCase):
    def setUp(self) -> None:
        self.workflow = load(".github/workflows/site.yml")
        self.build = self.workflow["jobs"]["build"]
        self.deploy = self.workflow["jobs"]["deploy"]
        self.alpha = load(".github/workflows/publish.yml")["jobs"]["site"]
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def test_only_opted_in_protected_release_tags_can_build(self) -> None:
        self.assertEqual(self.workflow["on"], {"release": {"types": ["published"]}, "workflow_call": None})
        self.assertEqual(self.alpha["needs"], "prerelease")
        self.assertEqual(self.alpha["uses"], "./.github/workflows/site.yml")
        self.assertNotIn("secrets", self.alpha)
        context = {
            "github.repository": REPOSITORY,
            "github.ref_type": "tag",
            "github.ref_protected": "true",
            "github.event_name": "release",
            "vars.SITE_PUBLISH": "true",
        }
        self.assertTrue(selected(self.alpha["if"], context))
        self.assertFalse(selected(self.alpha["if"], context | {"vars.SITE_PUBLISH": ""}))
        self.assertTrue(selected(self.build["if"], context))
        self.assertTrue(selected(self.build["if"], context | {"github.event_name": "push"}))
        for key, value in (
            ("github.repository", "other/repository"),
            ("github.ref_type", "branch"),
            ("github.ref_protected", "false"),
            ("github.event_name", "pull_request"),
            ("github.event_name", "pull_request_target"),
            ("vars.SITE_PUBLISH", ""),
            ("vars.SITE_PUBLISH", "false"),
        ):
            with self.subTest(key=key, value=value):
                self.assertFalse(selected(self.build["if"], context | {key: value}))

    def test_static_build_receives_the_tag_that_passed_verification(self) -> None:
        build = step(self.build, name="Build the public pages without deployment credentials")
        self.assertEqual(
            build.get("env"),
            {"PRISM3D_SITE_VERSION": "${{ github.ref_name }}", "PRISM3D_SITE_STAGE": "${{ vars.PRISM3D_SITE_STAGE }}"},
        )

    def test_only_published_tags_still_pointing_to_the_checked_out_main_commit_pass(self) -> None:
        def git(*args: str) -> str:
            return output(["git", *args], cwd=self.root).strip()

        git("init", "-qb", "main")
        git("config", "user.email", "test@example.com")
        git("config", "user.name", "Test")
        git("commit", "--allow-empty", "--no-gpg-sign", "-qm", "Release")
        git("tag", "v1")
        git("update-ref", "refs/remotes/origin/main", "HEAD")
        first = git("rev-parse", "HEAD")
        script = step(self.build, step_id="verify")["run"]
        client = self.root / "gh"
        client.write_text('#!/bin/sh\necho "$DRAFT"\n')
        client.chmod(0o755)

        def verify(sha: str, draft: str = "false") -> int:
            env = {
                "PATH": f"{self.root}:{os.environ['PATH']}",
                "GITHUB_SHA": sha,
                "GITHUB_REF": "refs/tags/v1",
                "GITHUB_REF_NAME": "v1",
                "GITHUB_REPOSITORY": REPOSITORY,
                "DRAFT": draft,
            }
            return run(["bash", "-ec", script], cwd=self.root, env=env, check=False, capture=True).returncode

        self.assertEqual(verify(first), 0)
        self.assertNotEqual(verify(first, "true"), 0)
        git("commit", "--allow-empty", "--no-gpg-sign", "-qm", "Not on main")
        other = git("rev-parse", "HEAD")
        self.assertNotEqual(verify(first), 0)
        self.assertNotEqual(verify(other), 0)
        git("tag", "-f", "v1")
        self.assertNotEqual(verify(other), 0)

    def test_deploy_uses_the_same_runs_static_artifact_without_checkout_or_build_permissions(self) -> None:
        self.assertEqual(self.workflow["permissions"], {})
        self.assertEqual(self.deploy["needs"], "build")
        self.assertNotIn("if", self.deploy)
        self.assertEqual(self.deploy["environment"], "site-production")
        self.assertNotIn("permissions", self.deploy)
        downloaded = [item["with"] for item in self.deploy["steps"] if "path" in item.get("with", {})]
        self.assertEqual(len(downloaded), 1)
        self.assertEqual(downloaded[0]["name"], self.build["steps"][-1]["with"]["name"])
        self.assertNotIn("run-id", downloaded[0])
        self.assertNotIn("github-token", downloaded[0])
        self.assertEqual(downloaded[0]["digest-mismatch"], "error")
        self.assertEqual(self.build["steps"][0]["with"]["ref"], "${{ github.sha }}")
        actions = [item["uses"].split("@")[0] for item in self.deploy["steps"] if "uses" in item]
        self.assertEqual(actions, ["actions/setup-node", "actions/download-artifact"])

    def test_missing_configuration_or_worker_code_stops_before_the_client_and_client_failure_propagates(self) -> None:
        client = self.root / "cli/node_modules/.bin/wrangler"
        client.parent.mkdir(parents=True)
        client.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > args\nexit "$STATUS"\n')
        client.chmod(0o755)
        pages = self.root / "pages"
        pages.mkdir()
        script = step(self.deploy, step_id="pages")["run"]
        args = self.root / "args"

        def deploy(**overrides: str) -> int:
            env = {
                "RUNNER_TEMP": str(self.root),
                "GITHUB_SHA": "a" * 40,
                "CLOUDFLARE_ACCOUNT_ID": "example",
                "CLOUDFLARE_API_TOKEN": "stand-in",
                "PAGES_PROJECT": "project",
                "STATUS": "0",
            }
            return run(
                ["bash", "-ec", script], cwd=self.root, env=env | overrides, check=False, capture=True
            ).returncode

        self.assertNotEqual(deploy(), 0)
        (pages / "index.html").touch()
        for key in ("CLOUDFLARE_API_TOKEN", "CLOUDFLARE_ACCOUNT_ID", "PAGES_PROJECT"):
            self.assertNotEqual(deploy(**{key: ""}), 0)
        worker = pages / "_worker.js"
        worker.touch()
        self.assertNotEqual(deploy(), 0)
        self.assertFalse(args.exists())
        worker.unlink()
        self.assertEqual(deploy(STATUS="17"), 17)
        self.assertEqual(deploy(), 0)
        self.assertEqual(
            args.read_text().splitlines(),
            ["pages", "deploy", str(pages), "--project-name", "project", "--branch", "main", "--commit-hash", "a" * 40],
        )
