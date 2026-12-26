import itertools
import re
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.changes import FULL, SERVICES, WEB
from tools.ci.coverage.owners import read_owners
from tools.ci.rust_owners import OWNER_PACKAGES
from tools.ci.web_owners import OWNERS
from tools.process import ROOT, output
from tools.workflows import load, step

UPLOAD_ACTION = "./.github/actions/upload-runtime-evidence"


def selects_owner(condition: str, owners: set[str]) -> bool:
    """Evaluate the publication action's owner membership guard."""
    match = re.fullmatch(r"contains\(fromJSON\(steps\.reports\.outputs\.owners\), '([\w-]+)'\)", condition)
    if match is None:
        raise AssertionError(f"unsupported owner guard: {condition}")
    return match[1] in owners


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
        uploads = [s for s in steps if "flags" in s.get("with", {})]
        for flag in read_owners():
            with self.subTest(flag=flag):
                (upload,) = [s["with"] for s in uploads if selects_owner(s["if"], {flag})]
                name = upload["name"].replace("${{ github.run_id }}", "123").replace("${{ github.run_attempt }}", "2")
                path = upload["files"].replace("${{ inputs.reports-dir }}", "reports")
                self.assertEqual(upload["flags"], flag)
                self.assertEqual(path, f"reports/{flag}.lcov")
                self.assertEqual(name, f"123-2-{flag}")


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
    def test_alpha_notes_link_to_the_install_guide_at_the_release_tag(self) -> None:
        job = load(".github/workflows/publish.yml")["jobs"]["prerelease"]
        announce = step(job, name="Announce the public alpha without making it latest")
        tag = "v2026.12.0-alpha.7"
        with TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "dist").mkdir()
            # Capture arguments without a registry, release credentials or network access.
            client = root / "gh"
            client.write_text('#!/bin/sh\nprintf "%s\\n" "$@"\n')
            client.chmod(0o755)
            env = {"PATH": str(root), "GITHUB_REPOSITORY": "example/workshop", "GITHUB_REF_NAME": tag}
            args = output(
                ["/bin/bash", "-ec", "sha256sum() { :; }\n" + announce["run"]], cwd=root, env=env
            ).splitlines()
        notes = args[args.index("--notes") + 1]
        guide = "deploy/alpha/README.md"
        self.assertIn(f"https://github.com/example/workshop/blob/{tag}/{guide}", notes.split())
        self.assertTrue((ROOT / guide).is_file())

    def test_only_an_alpha_tag_push_starts_publication(self) -> None:
        workflow = load(".github/workflows/publish.yml")
        self.assertEqual(workflow["on"], {"push": {"tags": ["v*.*.*-alpha.*"]}})

    def test_each_publishing_job_runs_only_after_the_one_before_it_succeeds(self) -> None:
        jobs = load(".github/workflows/publish.yml")["jobs"]
        chain = ["plan", "build", "publish", "public", "promote", "prerelease"]
        for before, after in itertools.pairwise(chain):
            with self.subTest(job=after):
                self.assertEqual(jobs[after]["needs"], before)
                self.assertNotIn("if", jobs[after])
