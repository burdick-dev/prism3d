import itertools
import json
import os
import re
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any
from unittest.mock import patch

from tools.ci.changes import FULL, SERVICES, WEB, select
from tools.ci.coverage.owners import read_owners
from tools.ci.gate import JOBS
from tools.ci.rust_owners import OWNER_PACKAGES
from tools.ci.tests.gate_test import results
from tools.ci.web_owners import OWNERS
from tools.e2e.sandbox import COMPOSED_IMAGE_PROJECT, Sandbox
from tools.process import ROOT, run
from tools.workflows import load, step

UPLOAD_ACTION = "./.github/actions/upload-runtime-evidence"


def contains_check(condition: str, outputs: dict[str, str]) -> bool:
    """Evaluate the simple array guard used by the scoped jobs and package steps."""
    match = re.fullmatch(
        r"contains\(fromJSON\((?:needs\.changes|steps\.filter|steps\.reports)\.outputs\.([\w-]+)\), '([\w-]+)'\)",
        condition,
    )
    if match is None:
        raise AssertionError(f"unsupported selection guard: {condition}")
    key, value = match.groups()
    return value in json.loads(outputs[key])


class RepositoryWorkflow(unittest.TestCase):
    def setUp(self) -> None:
        self.workflow = load(".github/workflows/repo.yml")
        self.jobs: dict[str, Any] = self.workflow["jobs"]

    def test_repository_is_reusable_only_and_policy_checks_and_main_publication_stay_automatic(self) -> None:
        self.assertEqual(set(self.workflow["on"]), {"workflow_call"})
        for path in (ROOT / ".github/workflows").glob("*.y*ml"):
            workflow = load(str(path.relative_to(ROOT)))
            callers = [job.get("uses") for job in workflow["jobs"].values()]
            self.assertNotIn("./.github/workflows/repo.yml", callers, path.name)
        for name in ("attribution", "semgrep"):
            self.assertIn("pull_request", load(f".github/workflows/{name}.yml")["on"])
        main = load(".github/workflows/main-coverage.yml")
        self.assertEqual(main["on"], {"push": {"branches": ["main"]}})
        self.assertIn("pull_request", load(".rwx/benchmark.yml")["on"]["github"])

    def test_the_gate_always_runs_and_waits_for_every_other_job_including_new_ones(self) -> None:
        gate = self.jobs["repository"]
        self.assertEqual((gate["name"], gate["if"]), ("Repository", "always()"))
        self.assertEqual(sorted(gate["needs"]), sorted(name for name in self.jobs if name != "repository"))
        self.assertEqual(set(gate["needs"]), JOBS)

    def test_no_planned_owner_is_missing_a_runner_or_coverage_flag(self) -> None:
        self.assertEqual(SERVICES, set(OWNER_PACKAGES))
        self.assertEqual(WEB, set(OWNERS))
        self.assertCountEqual(FULL.coverage, read_owners().keys())

    def test_each_owner_selects_just_its_own_codecov_upload(self) -> None:
        steps = load(".github/actions/publish-coverage/action.yml")["runs"]["steps"]
        uploads = [s for s in steps if "flags" in s.get("with", {})]
        for flag in read_owners():
            with self.subTest(flag=flag):
                selection = {"owners": json.dumps([flag])}
                (upload,) = [s["with"] for s in uploads if contains_check(s["if"], selection)]
                name = upload["name"].replace("${{ github.run_id }}", "123").replace("${{ github.run_attempt }}", "2")
                path = upload["files"].replace("${{ inputs.reports-dir }}", "reports")
                self.assertEqual(upload["flags"], flag)
                self.assertEqual(path, f"reports/{flag}.lcov")
                self.assertEqual(name, f"123-2-{flag}")

    def package_steps(self, outputs: dict[str, str]) -> set[str]:
        steps = {
            "workshop-package": "Check Workshop Compose and Helm",
            "filament-package": "Check standalone Filament Compose and Helm",
            "tailscale-package": "Check the Tailscale Compose file",
            "catalog": "Build the catalog stage with FILAMENT_CATALOG_REFERENCE naming another catalog",
            "project-storage": "Check packaged Projects Storage boundaries",
            "project-search": "Check private SearXNG transport",
        }
        return {
            label
            for label, name in steps.items()
            if contains_check(step(self.jobs["package"], name=name)["if"], outputs)
        }

    def test_workflow_guards_use_the_same_scoped_inputs_as_repository(self) -> None:
        for path, active in (
            ("docs/guides/filament-standalone.md", set()),
            ("apps/printers/web/src/example.ts", {"scripts", "lint"}),
            ("apps/printers/service/migrations/sqlite/0100_history.sql", {"migrations"}),
            ("deploy/compose/filament.settings.yaml", {"package", "filament-package"}),
            ("docker/filament-catalog.Dockerfile", {"package", "catalog"}),
            (".github/workflows/attribution.yml", {"scripts", "lint"}),
        ):
            with self.subTest(path=path):
                plan = select([path], {}).outputs()
                chosen = {job for job in ("scripts", "lint", "package") if contains_check(self.jobs[job]["if"], plan)}
                migrations = step(self.jobs["changes"], name="Check migration numbers across the PR checkout")
                if contains_check(migrations["if"], plan):
                    chosen.add("migrations")
                if "package" in chosen:
                    chosen.update(self.package_steps(plan))
                self.assertEqual(chosen, active)

    def test_repository_workflow_step_accepts_a_docs_only_run_and_blocks_bad_verdicts(self) -> None:
        evaluate = step(self.jobs["repository"], name="Verify all applicable jobs completed successfully")["run"]
        plans = (
            (["docs/development/ci.md"], {"changes"}, "changes"),
            (
                ["apps/printers/service/tests/preferences.rs"],
                {"changes", "scripts", "rust-lint", "service", "rust-report", "coverage"},
                "service",
            ),
        )
        with TemporaryDirectory() as directory:
            for paths, completed, job in plans:
                for verdict in ("success", "failure", "cancelled", "skipped"):
                    with self.subTest(paths=paths, verdict=verdict):
                        statuses = results(select(paths, {}), completed)
                        statuses[job]["result"] = verdict
                        invocation = run(
                            ["bash", "-e", "-c", evaluate],
                            env={
                                **os.environ,
                                "JOBS": json.dumps(statuses),
                                "GITHUB_SHA": "tested-merge",
                                "RECEIPTS": str(Path(directory) / "not-downloaded"),
                            },
                            capture=True,
                            check=False,
                        )
                        self.assertEqual(invocation.returncode, 0 if verdict == "success" else 1)

    def test_the_workflow_build_project_reaches_the_sandbox_without_rebuilding(self) -> None:
        project = self.jobs["e2e"]["env"][COMPOSED_IMAGE_PROJECT]
        project = project.replace("${{ github.run_id }}", "123").replace("${{ github.run_attempt }}", "2")
        project = project.replace("${{ matrix.suite }}", "composed-postgres")
        with patch.dict(os.environ, {COMPOSED_IMAGE_PROJECT: project}), patch("tools.e2e.sandbox.run") as run:
            sandbox = Sandbox("composed-postgres", None)
            sandbox.build()
            self.assertCountEqual(
                [call.args[0] for call in run.call_args_list],
                [
                    ["docker", "tag", "--", f"{project}-{name}", f"{sandbox.project}-{name}"]
                    for name in ("prism3d", "workshop-schema", "projects", "mocks")
                ],
            )

    def test_coverage_starts_without_waiting_for_the_browser_scenarios(self) -> None:
        self.assertEqual(
            sorted(self.jobs["coverage"]["needs"]),
            [
                "changes",
                "lint",
                "package",
                "rust-lint",
                "rust-report",
                "scripts",
                "service",
                "web-build",
                "web-release",
            ],
        )

    def test_app_browser_is_independent_of_release_jobs_and_completes_each_selected_cell(self) -> None:
        job = self.jobs["app-browser"]
        self.assertEqual(job["needs"], "changes")
        self.assertIs(job["strategy"]["fail-fast"], False)
        self.assertFalse(job.get("continue-on-error", False))
        self.assertNotIn("if", step(job, name="Run the selected standalone browser suite"))

    def test_only_contract_owners_run_owner_and_stand_in_projects(self) -> None:
        job = self.jobs["app-browser"]
        contracts = step(job, name="Run the same conformance tests against the owner and stand-in")
        guard = re.fullmatch(r"contains\(fromJSON\('([^']+)'\), matrix.app\)", contracts["if"])
        assert guard
        owners = json.loads(guard[1])
        self.assertEqual({app for app in FULL.browser if app in owners}, {"filament", "printers", "projects"})

    def test_real_sandboxes_run_independently_and_each_records_its_own_merge_receipt(self) -> None:
        job = self.jobs["e2e"]
        images = self.jobs["images"]
        self.assertEqual(images["needs"], "changes")
        self.assertIs(images["strategy"]["fail-fast"], False)
        self.assertCountEqual(job["needs"], ["changes", "images"])
        self.assertIn("images", self.jobs["repository"]["needs"])
        self.assertNotIn("images", self.jobs["coverage"]["needs"])
        fetch = step(job, name="Fetch only this run's selected images")["with"]
        self.assertEqual(fetch["digest-mismatch"], "error")
        self.assertNotIn("github-token", fetch)
        self.assertNotIn("run-id", fetch)
        self.assertIn("e2e", self.jobs["repository"]["needs"])
        self.assertIs(job["strategy"]["fail-fast"], False)
        self.assertFalse(job.get("continue-on-error", False))
        self.assertNotIn("if", step(job, name="Run the selected disposable sandbox"))
        matrix = job["strategy"]["matrix"]["suite"]
        key = re.fullmatch(r"\$\{\{ fromJSON\(needs\.changes\.outputs\.([\w-]+)\) }}", matrix)
        assert key
        suites = json.loads(FULL.outputs()[key[1]])
        record = step(job, name="Record the completed sandbox")
        with TemporaryDirectory() as directory:
            for suite in suites:
                env = {**os.environ, "GITHUB_SHA": "merge", "RUNNER_TEMP": directory, "SUITE": suite}
                run(["bash", "-e", "-c", record["run"]], env=env)
            self.assertEqual(
                {p.name: p.read_text().strip() for p in Path(directory).iterdir()},
                {
                    "filament-sqlite": "merge",
                    "filament-postgres": "merge",
                    "printers-sqlite": "merge",
                    "printers-postgres": "merge",
                    "projects-sqlite": "merge",
                    "projects-postgres": "merge",
                    "composed-sqlite": "merge",
                    "composed-postgres": "merge",
                },
            )


class RustCoverageWorkflows(unittest.TestCase):
    def test_cache_jobs_share_the_setup_and_only_main_can_save(self) -> None:
        main = load(".github/workflows/main-coverage.yml")["jobs"]["rust"]
        pr = load(".github/workflows/repo.yml")["jobs"]["service"]
        main_cache = step(main, name="Cache coverage build dependencies for pull requests")
        pr_cache = step(pr, name="Restore coverage dependencies built by main")
        for job, cache in ((main, main_cache), (pr, pr_cache)):
            (setup,) = [item for item in job["steps"] if item.get("uses") == "./.github/actions/setup-rust-coverage"]
            self.assertLess(job["steps"].index(setup), job["steps"].index(cache))
        self.assertEqual(main_cache["uses"], pr_cache["uses"])
        guard = re.fullmatch(r"\$\{\{ matrix.engine == '(\w+)' }}", main_cache["with"]["save-if"])
        assert guard
        writers = [engine for engine in main["strategy"]["matrix"]["engine"] if engine == guard[1]]
        self.assertEqual(writers, ["postgres"])
        self.assertEqual(pr_cache["with"], {**main_cache["with"], "save-if": False})

    def test_toolchain_install_uses_a_runner_local_rustup_home(self) -> None:
        action = load(".github/actions/setup-rust-coverage/action.yml")["runs"]
        isolate = step(action, name="Isolate the coverage Rust toolchain")
        (install,) = [item for item in action["steps"] if item.get("uses", "").startswith("dtolnay/rust-toolchain@")]
        self.assertLess(action["steps"].index(isolate), action["steps"].index(install))
        with TemporaryDirectory() as directory:
            runner_temp = Path(directory) / "runner temp"
            github_env = Path(directory) / "github-env"
            run(
                ["bash", "-e", "-c", isolate["run"]],
                env={**os.environ, "RUNNER_TEMP": str(runner_temp), "GITHUB_ENV": str(github_env)},
            )
            self.assertEqual(
                dict(line.split("=", 1) for line in github_env.read_text().splitlines()),
                {"RUSTUP_HOME": str(runner_temp / "rust-coverage-toolchains")},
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
