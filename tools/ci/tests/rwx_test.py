import json
import os
import tempfile
import unittest
from pathlib import Path
from shutil import copy
from unittest.mock import patch

from tools.ci.changes import FULL, Selection, select
from tools.ci.coverage.owners import read_owners
from tools.ci.coverage.reports import validated
from tools.ci.rust_owners import RUST_LANES
from tools.ci.rwx import generate, setup, tasks_for
from tools.ci.rwx_evidence import bind_inputs, check, fingerprint
from tools.ci.rwx_owners import coverage_task, web_dependencies
from tools.process import ROOT, run


class PrimaryPlan(unittest.TestCase):
    def test_docs_generate_only_their_own_check_and_start_no_installers(self) -> None:
        plan = select(["docs/development/ci.md"], {})
        with tempfile.TemporaryDirectory() as directory, patch("tools.ci.rwx.write_selection", return_value=plan):
            generate({"RWX_VALUES": directory, "RWX_DYNAMIC_TASKS": directory})
            written = {p.name: p.read_text() for p in Path(directory).iterdir()}
        tasks = json.loads(written.pop("checks.yml"))
        self.assertEqual(written, {"web": "no", "rust": "no", "bun": "no", "instrument": "no", "captain": "no"})
        self.assertEqual(tasks, [{"key": "docs", "use": "selection", "run": "python3 -B -m tools.ci.docs"}])

    def test_generated_jobs_follow_owner_selection_including_peers(self) -> None:
        for plan in (
            FULL,
            select(["apps/printers/service/src/printers/history.rs"], {}),
            select(["apps/production/service/src/lib.rs"], {}),
            select(["apps/filament/web/src/inventory.ts"], {}),
            select(["crates/contracts/src/machines/print_records_v1.rs"], {}),
            select(["tools/ci/tests/workflow_test.py"], {}),
            select(["tools/e2e/sandbox.py"], {}),
        ):
            with self.subTest(plan=plan):
                tasks = tasks_for(plan)
                keys = {t["key"] for t in tasks}
                self.assertEqual(len(keys), len(tasks))
                self.assertEqual({f"rust-{lane}" for lane in plan.rust_lanes}, keys & {f"rust-{n}" for n in RUST_LANES})
                self.assertEqual({f"web-{owner}" for owner in plan.web}, keys & {f"web-{n}" for n in FULL.web})
                self.assertEqual("web-release" in keys, bool(plan.web))
                self.assertEqual("rust-lint" in keys, bool(plan.rust_lint))
                self.assertEqual("coverage" in keys, bool(plan.coverage))
                self.assertEqual("coverage-gate" in keys, bool(plan.coverage))
                self.assertEqual(keys & {"scripts", "package", "lint"}, plan.tool_jobs)
                self.assertEqual("migrations" in keys, "migrations" in plan.checks)
                self.assertTrue({f"browser-{name}" for name in plan.browser} <= keys)
                self.assertTrue(set(plan.sandboxes) <= keys)
                self.assertEqual(setup(tasks)["instrument"], bool(plan.rust_lanes))

    def test_web_scope_and_installation_do_not_depend_on_unrelated_jobs(self) -> None:
        plan = Selection(web=frozenset({"printers"}))
        tasks = tasks_for(plan)
        self.assertEqual(setup(tasks), {"bun": True, "web": True, "rust": False, "instrument": False, "captain": True})
        web = next(task for task in tasks if task["key"] == "web-printers")
        self.assertEqual(web["use"], ["web-dependencies", "captain"])
        filters = web["filter"]
        assert isinstance(filters, list)
        self.assertTrue({"bun.lock", "shared/web", "apps/printers/web", "tools/ci/web_owners.py"} <= set(filters))
        self.assertNotIn("apps/projects/web", filters)
        self.assertNotIn(".git", filters)

    def test_rust_lint_commands_load_with_only_their_filtered_python_inputs(self) -> None:
        task = next(task for task in tasks_for(FULL) if task["key"] == "rust-lint")
        filters = task["filter"]
        assert isinstance(filters, list)
        with tempfile.TemporaryDirectory() as directory:
            for pattern in filters:
                for source in ROOT.glob(pattern):
                    if source.suffix == ".py":
                        destination = Path(directory) / source.relative_to(ROOT)
                        destination.parent.mkdir(parents=True, exist_ok=True)
                        copy(source, destination)
            for command in str(task["run"]).splitlines():
                result = run(
                    [*command.split(), "--help"],
                    cwd=Path(directory),
                    env={"PATH": os.environ["PATH"]},
                    capture=True,
                    check=False,
                )
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_workspace_installs_and_consumers_include_the_site_manifest_but_not_its_pages(self) -> None:
        tasks = {task["key"]: task for task in tasks_for(FULL)}
        consumers = [tasks[key] for key in ("web-release", "web-help", "image-web", "browser-help", "printers-web")]
        for task in [*consumers, web_dependencies(main=True), web_dependencies(main=False)]:
            with self.subTest(task=task["key"]):
                baseline = fingerprint(task, [])
                self.assertNotEqual(fingerprint(task, ["100644 blob a\tsite/package.json"]), baseline)
                self.assertEqual(fingerprint(task, ["100644 blob b\tsite/src/docs.ts"]), baseline)

    def test_help_changes_invalidate_only_tasks_that_build_the_publication(self) -> None:
        tasks = {task["key"]: task for task in tasks_for(FULL)}
        for key, apps in (
            ("web-printers", {"printers"}),
            ("web-host", set()),
            ("web-shared", set()),
            ("browser-help", {"help"}),
            ("browser-filament", {"filament", "settings"}),
            ("printers-web", {"printers", "settings", "help"}),
            ("web-release", FULL.browser),
            ("image-web", FULL.browser),
        ):
            task = tasks[key]
            baseline = fingerprint(task, [])
            for app in FULL.browser:
                for file in ("guide.md", "guide/images/example.webp"):
                    with self.subTest(task=key, app=app, file=file):
                        entry = f"100644 blob new\tapps/{app}/help/{file}"
                        self.assertEqual(fingerprint(task, [entry]) != baseline, app in apps)

    def test_only_test_producers_have_captain_and_filtered_producers_include_the_adapter(self) -> None:
        for task in tasks_for(FULL):
            key = str(task["key"])
            with self.subTest(key=key):
                producer = key in {"scripts", "lint", *FULL.sandboxes} or (
                    key.startswith(("rust-", "web-", "browser-", "composed-")) and key != "rust-lint"
                )
                self.assertEqual(setup([task])["captain"], producer)
                if producer and "filter" in task:
                    filters = task["filter"]
                    assert isinstance(filters, list)
                    self.assertIn("tools/ci/rwx_results.py", filters)
                    self.assertEqual(task.get("cache", True), key != "rust-shared" and not key.startswith("browser-"))
                    if key.startswith("rust-"):
                        self.assertIn("tools/ci/rust_results.py", filters)

    def test_git_labels_are_uncached_metadata_only_on_reporting_tasks(self) -> None:
        for task in tasks_for(FULL):
            with self.subTest(key=task["key"]):
                env = task.get("env", {})
                assert isinstance(env, dict)
                metadata = {k for k in env if k.startswith("REPORT_")}
                expected = {"REPORT_SHA", "REPORT_BRANCH", "REPORT_SUBJECT"} if setup([task])["captain"] else set()
                self.assertEqual(metadata, expected)
                for name in metadata:
                    self.assertEqual(env[name]["cache-key"], "excluded")

    def test_missing_peer_coverage_cannot_be_replaced_by_the_owner_artifact(self) -> None:
        plan = select(["apps/printers/service/src/printers/history.rs"], {})
        task = coverage_task(plan)
        settings = task["env"]
        assert isinstance(settings, dict)
        self.assertEqual(
            {key for key in settings if key.startswith("RUST_")},
            {"RUST_PRINTERS", "RUST_PRISM3D", "RUST_FILAMENT_MACHINES"},
        )
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            env = {**os.environ, **settings, "PYTHONPATH": str(ROOT)}
            for lane in ("printers", "prism3d"):
                artifact = root / f"artifact-{lane}"
                (artifact / lane).mkdir(parents=True)
                env[f"RUST_{lane.upper()}"] = str(artifact)
            env["RUST_FILAMENT_MACHINES"] = env["RUST_PRINTERS"]
            result = run(["bash", "-eu", "-c", str(task["run"])], cwd=root, env=env, check=False, capture=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse((root / "reports").exists())

    def test_coverage_rechecks_restored_web_inputs_and_rejects_a_missing_report(self) -> None:
        tasks = tasks_for(Selection(web=frozenset({"printers"})))
        entry = "100644 blob ab\tbun.lock"
        keys = {str(t["key"]): fingerprint(t, [entry]) for t in tasks if str(t["key"]).startswith("web-")}
        with patch("tools.ci.rwx_evidence.output", return_value=entry + "\0"):
            bind_inputs(tasks)
        task = next(t for t in tasks if t["key"] == "coverage")
        self.assertIs(task["cache"], False)
        script = ["bash", "-eu", "-c", str(task["run"])]
        settings = task["env"]
        assert isinstance(settings, dict)
        self.assertEqual(json.loads(settings["COVERAGE_OWNERS"]), ["printers-web"])
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            env = {**os.environ, **settings, "PYTHONPATH": str(ROOT)}
            for key, name in (("WEB_PRINTERS", "printers-web"), ("WEB_RELEASE", "release")):
                source = root / key / name
                source.mkdir(parents=True)
                (source / "lcov.info").write_text(f"SF:apps/printers/web/src/{name}.ts\nDA:1,1\nend_of_record\n")
                check("record", keys[key.lower().replace("_", "-")], source.parent)
                env[key] = str(source.parent)
            for complete in (True, False):
                checkout = root / str(complete)
                checkout.mkdir()
                copy(ROOT / "codecov.yml", checkout)
                if not complete:
                    (root / "WEB_RELEASE/release/lcov.info").unlink()
                result = run(script, env=env, cwd=checkout, capture=True, check=False)
                self.assertEqual(result.returncode == 0, complete, result.stderr)
                if complete:
                    owner = read_owners(checkout / "codecov.yml")["printers-web"]
                    self.assertEqual(set(validated(checkout / "reports", [owner])), {owner})
