import itertools
import re
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.changes import FULL, SERVICES, WEB
from tools.ci.coverage.owners import read_owners
from tools.ci.rust_owners import OWNER_PACKAGES
from tools.ci.web_owners import OWNERS
from tools.process import output
from tools.workflows import load, step

UPLOAD_ACTION = "./.github/actions/upload-runtime-evidence"


def selects_owner(condition: str, owners: set[str]) -> bool:
    """Evaluate the publication action's owner membership guard."""
    match = re.fullmatch(r"contains\(fromJSON\(steps\.reports\.outputs\.owners\), '([\w-]+)'\)", condition)
    if match is None:
        raise AssertionError(f"unsupported owner guard: {condition}")
    return match[1] in owners


def render(value: str, context: dict[str, str]) -> str:
    return re.sub(r"\$\{\{ ([^}]+) \}\}", lambda match: context[match[1]], value)


class RequiredChecks(unittest.TestCase):
    def test_policy_checks_and_main_publication_stay_automatic(self) -> None:
        for name in ("attribution", "semgrep"):
            self.assertIn("pull_request", load(f".github/workflows/{name}.yml")["on"])
        main = load(".github/workflows/main-coverage.yml")
        self.assertEqual(main["on"], {"push": {"branches": ["main"]}})
        self.assertIn("pull_request", load(".rwx/benchmark.yml")["on"]["github"])

    def test_no_planned_owner_is_missing_a_runner_or_coverage_flag(self) -> None:
        self.assertEqual(SERVICES, set(OWNER_PACKAGES))
        self.assertEqual(WEB, set(OWNERS))
        self.assertCountEqual(FULL.coverage, read_owners().keys())

    def test_each_owner_selects_just_its_own_codecov_upload(self) -> None:
        steps = load(".github/actions/publish-coverage/action.yml")["runs"]["steps"]
        owner_action = "./.github/actions/upload-coverage-owner"
        uploads = [s for s in steps if s.get("uses") == owner_action]
        (codecov,) = load(owner_action[2:] + "/action.yml")["runs"]["steps"]
        for flag in read_owners():
            with self.subTest(flag=flag):
                (upload,) = [s["with"] for s in uploads if selects_owner(s["if"], {flag})]
                self.assertEqual(upload["flag"], flag)
                with_inputs = {
                    "inputs.flag": upload["flag"],
                    "inputs.reports-dir": "reports",
                    "github.run_id": "123",
                    "github.run_attempt": "2",
                    "fromJSON(inputs.target).merge": "a" * 40,
                    "fromJSON(inputs.target).base": "b" * 40,
                    "fromJSON(inputs.target).number": "17",
                }
                wire = {
                    key: render(codecov["with"][key], with_inputs)
                    for key in ("name", "files", "flags", "override_commit", "commit_parent", "override_pr")
                }
                self.assertEqual(
                    wire,
                    {
                        "name": f"123-2-{flag}",
                        "files": f"reports/{flag}.lcov",
                        "flags": flag,
                        "override_commit": "a" * 40,
                        "commit_parent": "b" * 40,
                        "override_pr": "17",
                    },
                )


class EvidenceWorkflows(unittest.TestCase):
    def test_only_main_pushes_and_manual_runs_collect_catalog_evidence(self) -> None:
        events = load(".github/workflows/repowise-evidence.yml")["on"]
        self.assertEqual(set(events), {"push", "workflow_dispatch"})
        self.assertEqual(events["push"], {"branches": ["main"]})
        self.assertEqual(events["workflow_dispatch"]["inputs"]["measurement"]["default"], "benchmark")

    def test_the_catalog_measurement_is_saved_even_when_its_upload_fails_the_job(self) -> None:
        job = load(".github/workflows/repowise-evidence.yml")["jobs"]["evidence"]
        save = step(job, name="Save the runtime measurement")
        upload = step(job, name="Upload runtime evidence to Repowise")
        self.assertLess(job["steps"].index(save), job["steps"].index(upload))
        self.assertEqual(save["with"]["path"], upload["with"]["evidence"])
        self.assertEqual(upload["uses"], UPLOAD_ACTION)
        self.assertFalse(job.get("continue-on-error", False))
        self.assertFalse(upload.get("continue-on-error", False))

    def test_the_browser_benchmark_keeps_its_results_before_an_upload_that_may_fail(self) -> None:
        steps = load(".github/workflows/web-benchmark.yml")["jobs"]["benchmark"]["steps"]
        names = [item.get("name") for item in steps]
        save = names.index("Save benchmark samples and summary")
        upload = names.index("Upload benchmark to Repowise")
        self.assertLess(save, upload)
        self.assertEqual(steps[upload]["uses"], UPLOAD_ACTION)
        self.assertIs(steps[upload]["continue-on-error"], True)


class PublishWorkflow(unittest.TestCase):
    def test_announcement_uses_the_reviewed_publisher_and_download_directory(self) -> None:
        job = load(".github/workflows/publish.yml")["jobs"]["prerelease"]
        announce = step(job, name="Announce the public alpha without making it latest")
        with TemporaryDirectory() as directory:
            root = Path(directory)
            # Capture arguments without a registry, release credentials or network access.
            client = root / "python3"
            client.write_text('#!/bin/sh\nprintf "%s\\n" "$@"\n')
            client.chmod(0o755)
            args = output(["/bin/bash", "-ec", announce["run"]], cwd=root, env={"PATH": str(root)}).splitlines()
        self.assertEqual(args, ["-m", "tools.release.ghcr", "announce", "dist"])

    def test_only_an_alpha_tag_push_starts_publication(self) -> None:
        workflow = load(".github/workflows/publish.yml")
        self.assertEqual(workflow["on"], {"push": {"tags": ["v*.*.*-alpha.*"]}})

    def test_fresh_runners_can_read_annotated_tags_and_only_announce_verified_evidence(self) -> None:
        jobs = load(".github/workflows/publish.yml")["jobs"]
        for name in ("plan", "build", "publish", "public", "promote", "prerelease"):
            with self.subTest(job=name):
                steps = jobs[name]["steps"]
                (checkout,) = [s["with"] for s in steps if s.get("uses", "").startswith("actions/checkout@")]
                self.assertEqual(checkout["fetch-depth"], 0)
                self.assertFalse(checkout["persist-credentials"])
                for item in steps:
                    if item.get("uses", "").startswith("actions/download-artifact@"):
                        self.assertEqual(item["with"]["digest-mismatch"], "error")
        self.assertEqual(jobs["public"]["steps"][-1]["with"]["name"], "verified-release")
        downloads = [
            s["with"]["name"]
            for s in jobs["prerelease"]["steps"]
            if s.get("uses", "").startswith("actions/download-artifact@")
        ]
        self.assertCountEqual(downloads, ["alpha-assets", "published-digests", "verified-release"])

    def test_each_publishing_job_runs_only_after_the_one_before_it_succeeds(self) -> None:
        jobs = load(".github/workflows/publish.yml")["jobs"]
        chain = ["plan", "build", "publish", "public", "promote", "prerelease"]
        for before, after in itertools.pairwise(chain):
            with self.subTest(job=after):
                self.assertEqual(jobs[after]["needs"], before)
                self.assertNotIn("if", jobs[after])
