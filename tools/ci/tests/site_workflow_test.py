"""Exercise site release guards and run the actual steps with local, non-network clients."""

import os
import re
import shutil
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.process import output, run
from tools.workflows import load, step

REPOSITORY = "burdick-dev/prism3d"
# The flags GitHub's runner passes. Without them, a bash started with a socket for its input reads
# the machine's startup file, which can reset PATH and run the real `gh` instead of the stand-in.
SHELL = ("bash", "--noprofile", "--norc", "-ec")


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
        self.assertEqual(set(self.workflow["on"]), {"release", "workflow_call"})
        self.assertEqual(self.workflow["on"]["release"], {"types": ["published"]})
        self.assertEqual(self.alpha["needs"], "prerelease")
        self.assertEqual(self.alpha["uses"], "./.github/workflows/site.yml")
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

    def test_alpha_passes_only_the_named_pages_secret_to_the_protected_deployment(self) -> None:
        token = "CLOUDFLARE_API_TOKEN"
        reference = "${{ secrets.CLOUDFLARE_API_TOKEN }}"
        self.assertEqual(self.alpha.get("secrets"), {token: reference})
        self.assertEqual(self.workflow["on"]["workflow_call"], {"secrets": {token: {"required": True}}})
        self.assertNotIn("environment", self.build)
        self.assertEqual(self.deploy["environment"], "site-production")
        recipients = [
            (job, item.get("id"), item["env"][token])
            for job, config in self.workflow["jobs"].items()
            for item in config["steps"]
            if token in item.get("env", {})
        ]
        self.assertEqual(recipients, [("deploy", "pages", reference)])

    def test_static_build_receives_the_tag_that_passed_verification(self) -> None:
        build = step(self.build, name="Build the public pages without deployment credentials")
        self.assertEqual(
            build.get("env"),
            {"PRISM3D_SITE_VERSION": "${{ github.ref_name }}", "PRISM3D_SITE_STAGE": "${{ vars.PRISM3D_SITE_STAGE }}"},
        )

    def test_only_beta_stages_verified_install_inputs_before_the_unprivileged_build(self) -> None:
        guides = step(self.build, step_id="guides")
        self.assertTrue(selected(guides["if"], {"vars.PRISM3D_SITE_STAGE": "beta"}))
        self.assertFalse(selected(guides["if"], {"vars.PRISM3D_SITE_STAGE": ""}))
        client = self.root / "python3"
        client.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > args\nexit "$STATUS"\n')
        client.chmod(0o755)
        output_file = self.root / "env"
        env = {
            "GITHUB_REF_NAME": "v2027.1.0-beta.1",
            "GITHUB_SHA": "b" * 40,
            "GITHUB_ENV": str(output_file),
            "RUNNER_TEMP": str(self.root),
            "PATH": str(self.root),
        }
        for status in ("1", "0"):
            result = run(["/bin/bash", "-ec", guides["run"]], cwd=self.root, env=env | {"STATUS": status}, check=False)
            self.assertEqual(result.returncode, int(status))
            self.assertEqual(output_file.exists(), status == "0")
        path = self.root / "guides.json"
        self.assertEqual(output_file.read_text(), f"PRISM3D_SITE_GUIDES={path}\n")
        self.assertEqual(
            (self.root / "args").read_text().splitlines(),
            ["-m", "tools.release.site", "--github", env["GITHUB_REF_NAME"], env["GITHUB_SHA"], str(path)],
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
            return run([*SHELL, script], cwd=self.root, env=env, check=False, capture=True).returncode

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

    def test_only_a_passing_build_marks_the_static_artifact_with_its_revision_and_attempt(self) -> None:
        build = step(self.build, name="Build the public pages without deployment credentials")
        dist = self.root / "site/dist"
        dist.mkdir(parents=True)
        bun = self.root / "bun"
        bun.write_text('#!/bin/sh\nif [ "$*" = "$FAIL" ]; then exit 13; fi\n')
        bun.chmod(0o755)
        env = {"PATH": str(self.root), "GITHUB_SHA": "a" * 40, "GITHUB_RUN_ID": "123", "GITHUB_RUN_ATTEMPT": "2"}
        marker = dist / "release-123.txt"
        for command in ("install --frozen-lockfile", "run check:site", "run build:site", "test site/__tests__"):
            with self.subTest(command=command):
                failed = run(
                    ["/bin/bash", "-ec", build["run"]], cwd=self.root, env=env | {"FAIL": command}, check=False
                )
                self.assertEqual(failed.returncode, 13)
                self.assertFalse(marker.exists())
        run(["/bin/bash", "-ec", build["run"]], cwd=self.root, env=env)
        self.assertEqual(marker.read_text().split(), ["a" * 40, "2"])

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
                "GITHUB_RUN_ID": "123",
                "CLOUDFLARE_ACCOUNT_ID": "example",
                "CLOUDFLARE_API_TOKEN": "stand-in",
                "PAGES_PROJECT": "prism3d-live",
                "STATUS": "0",
            }
            return run([*SHELL, script], cwd=self.root, env=env | overrides, check=False, capture=True).returncode

        marker = pages / "release-123.txt"
        marker.write_text("a" * 40 + " 2\n")
        self.assertNotEqual(deploy(), 0)
        (pages / "index.html").touch()
        marker.unlink()
        self.assertNotEqual(deploy(), 0)
        marker.touch()
        self.assertNotEqual(deploy(), 0)
        marker.write_text("a" * 40 + " 2\n")
        self.assertNotEqual(deploy(PAGES_PROJECT="prism3d"), 0)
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
            [
                "pages",
                "deploy",
                str(pages),
                "--project-name",
                "prism3d-live",
                "--branch",
                "main",
                "--commit-hash",
                "a" * 40,
            ],
        )

    def test_publication_requires_the_same_artifact_on_the_public_domain_without_credentials(self) -> None:
        confirm = step(self.deploy, step_id="confirm")
        self.assertEqual(self.deploy["steps"][-1], confirm)
        self.assertNotIn("env", confirm)
        self.assertFalse(confirm.get("continue-on-error", False))
        pages = self.root / "pages"
        pages.mkdir()
        marker = "a" * 40 + " 2\n"
        (pages / "release-123.txt").write_text(marker)
        # Only the local stand-in and the byte comparator are on the search path.
        client = self.root / "curl"
        client.write_text(
            '#!/bin/sh\nwhile [ "$#" -gt 0 ] && [ "$1" != --output ]; do shift; done\n'
            '[ "$3" = "https://prism3d.app/release-123.txt?check=3" ] || exit 12\n'
            'printf "%s" "$RESPONSE" > "$2"\nexit "$STATUS"\n'
        )
        client.chmod(0o755)
        comparator = shutil.which("cmp")
        if not comparator:
            self.fail("cmp is required")
        (self.root / "cmp").symlink_to(comparator)

        def verify(response: str, status: int = 0) -> int:
            env = {
                "PATH": str(self.root),
                "RUNNER_TEMP": str(self.root),
                "GITHUB_RUN_ID": "123",
                # Retrying the deploy job reuses the approved artifact from the earlier build.
                "GITHUB_RUN_ATTEMPT": "3",
                "RESPONSE": response,
                "STATUS": str(status),
            }
            return run(
                ["/bin/bash", "-ec", confirm["run"]], cwd=self.root, env=env, check=False, capture=True
            ).returncode

        self.assertEqual(verify(marker, 22), 22)
        for stale in ("", "<html>Product</html>", "b" * 40 + " 2\n", "a" * 40 + " 1\n"):
            with self.subTest(stale=stale):
                self.assertNotEqual(verify(stale), 0)
        self.assertEqual(verify(marker), 0)
