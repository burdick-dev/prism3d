"""Exercise the RWX image graph without storing or running any workshop containers."""

import hashlib
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from tools.ci.changes import FULL, Selection
from tools.ci.rwx_browser import browser_tasks
from tools.e2e.rwx_images import STAGES, assembly_cli, composed_receipts, image_tasks, sandbox_task
from tools.process import run

STAND_INS = """
record() { printf '%s\\n' "$(printf '%s\\t' "$@")" >> "$LOG"; }
git() { test "$*" = "rev-parse HEAD" && echo tested-merge; }
docker() {
    record docker "$@"
    case "$1 $2" in
        "buildx create") echo disposable-builder ;;
        "buildx build")
            for arg in "$@"; do
                case "$arg" in
                    --cache-to=*) dir=${arg#*dest=}; echo manifest > "${dir%%,*}/index.json" ;;
                esac
            done ;;
        "buildx bake") read -r plan && test "$plan" = plan && test "$FAIL" != bake ;;
    esac
}
sudo() { mkdir -p "${@: -1}"; }
python3() {
    record python3 "$@" "$PRISM3D_E2E_COMPOSED_IMAGE_PROJECT"
    if [[ $4 = bake ]]; then echo plan; fi
    if [[ $4 = Playwright && $FAIL = test ]]; then return 1; fi
}
"""


class ImageBuilds(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch("tools.e2e.rwx_images.CACHE_ROOT", str(self.root)))

    def commands(self, task: dict[str, object], *, fail: str = "") -> list[list[str]]:
        log = self.root / "commands"
        log.write_text("")
        with tempfile.TemporaryDirectory(dir=self.root) as home:
            result = run(
                ["bash", "-c", STAND_INS + str(task["run"])],
                env={
                    **os.environ,
                    "HOME": home,
                    "LOG": str(log),
                    "RWX_TASK_ID": "123",
                    "RWX_VALUES": str(self.root),
                    "FAIL": fail,
                },
                cwd=self.root,
                capture=True,
                check=False,
            )
        self.assertEqual(result.returncode == 0, not fail, result.stderr)
        return [line.rstrip().split("\t") for line in log.read_text().splitlines()]

    def test_an_isolated_browser_never_schedules_image_builds(self) -> None:
        tasks = browser_tasks(Selection(browser=frozenset({"printers"})))
        self.assertEqual([t["key"] for t in tasks], ["e2e-dependencies", "browser-printers"])

    def test_manifests_are_shared_but_app_sources_are_not(self) -> None:
        self.assertLessEqual(
            {"Cargo.lock", "rust-toolchain.toml", "apps/*/service/Cargo.toml"}, set(STAGES["rust-source"])
        )
        self.assertIn("observations/service/Cargo.toml", STAGES["rust-source"])
        for service in ("printer-rust", "project-rust", "filament-rust", "projects-fixture-rust"):
            self.assertLessEqual(set(STAGES["rust-source"]), set(STAGES[service]))
            self.assertNotIn("observations/service", STAGES[service])
            self.assertIn("storage/service", STAGES[service])
            self.assertIn("shared/snapshots", STAGES[service])
            self.assertIn("!shared/snapshots/tests", STAGES[service])
            self.assertIn("!storage/service/tests", STAGES[service])
            self.assertNotIn("apps/*/service", STAGES[service])
        self.assertIn("apps/projects/service", STAGES["project-rust"])
        self.assertNotIn("apps/projects/service", STAGES["printer-rust"])
        self.assertIn("apps/filament/service", STAGES["filament-rust"])
        self.assertIn("apps/printers/service/migrations/postgres", STAGES["projects-fixture-rust"])
        self.assertNotIn("apps/printers/service", STAGES["projects-fixture-rust"])
        self.assertIn("apps/*/web", STAGES["web"])
        self.assertEqual(STAGES["mocks"], ["e2e/server"])
        for inputs in STAGES.values():
            self.assertTrue(set(inputs).isdisjoint({"e2e", "e2e/compose.yaml", "compose.yaml", "tools", ".git"}))

    def test_unverified_cli_plugin_is_never_made_executable(self) -> None:
        task = assembly_cli()
        script = STAND_INS + 'curl() { echo incorrect-download > "$4"; }\n' + str(task["run"])
        result = run(["bash", "-c", script], cwd=self.root, check=False, capture=True)
        self.assertNotEqual(result.returncode, 0)
        plugin = self.root / "cli/cli-plugins/docker-compose"
        self.assertTrue(plugin.is_file())
        self.assertFalse(os.access(plugin, os.X_OK))

    def test_builder_keys_hash_the_raw_manifest_and_fail_on_a_registry_error(self) -> None:
        bases = next(task for task in image_tasks(FULL.sandboxes) if task["key"] == "image-bases")
        # Use the image name as a different stand-in manifest for each base.
        inspect = 'docker() { test "$4" = --raw || return 1; printf %s "$5"; }\n'
        env = {**os.environ, "RWX_VALUES": str(self.root)}
        run(["bash", "-c", inspect + str(bases["run"])], env=env)
        for key, payload in (("rust", b"rust:1-bookworm"), ("bun", b"oven/bun:1")):
            self.assertEqual((self.root / key).read_text().split()[0], hashlib.sha256(payload).hexdigest())
        fail = "docker() { return 1; }\n"
        self.assertNotEqual(run(["bash", "-c", fail + str(bases["run"])], env=env, check=False).returncode, 0)

    def test_only_binaries_depend_on_the_shared_cargo_build(self) -> None:
        tasks = {t["key"]: t for t in image_tasks(FULL.sandboxes)}
        self.assertIs(tasks["image-bases"]["cache"], False)
        for stage in STAGES:
            with self.subTest(stage=stage):
                task = tasks[f"image-{stage}"]
                binary = stage in {"printer-rust", "project-rust", "filament-rust", "projects-fixture-rust"}
                self.assertEqual(task["use"], "image-rust-source" if binary else "selection")
                self.assertIs(task["docker"], True)
                self.assertEqual(
                    task["outputs"], {"filesystem": {"filter": {"workspace": [], "system": [str(self.root / stage)]}}}
                )
                create, build, cleanup = self.commands(task)
                self.assertEqual(create[:3], ["docker", "buildx", "create"])
                self.assertEqual(build[:3], ["docker", "buildx", "build"])
                self.assertIn("--output=type=cacheonly", build)
                self.assertEqual(f"--cache-from=type=local,src={self.root}/rust-source" in build, binary)
                self.assertIn(f"--cache-to=type=local,dest={self.root}/{stage},mode=max", build)
                if stage == "mocks":
                    self.assertEqual(build[-1], "e2e/server")
                else:
                    self.assertEqual(build[-3:], ["--target", stage, "."])
                self.assertEqual(cleanup, ["docker", "buildx", "rm", "disposable-builder"])

    def test_assembly_imports_each_cache_and_hands_the_same_tags_to_a_fresh_sandbox(self) -> None:
        suite = "composed-postgres"
        task = sandbox_task(suite)
        created, *commands, cleanup = self.commands(task)
        self.assertEqual(created[:3], ["docker", "buildx", "create"])
        compose = next(cmd for cmd in commands if cmd[0] == "python3" and cmd[4] == "bake")
        bake = next(cmd for cmd in commands if cmd[1:3] == ["buildx", "bake"])
        project = "prism3d-e2e-images-123"
        self.assertEqual(compose, ["python3", "-B", "-m", "tools.e2e.hosted", "bake", suite, project])
        self.assertIn("--load", bake)
        self.assertCountEqual(
            [arg for arg in bake if arg.startswith("--set=")],
            [
                f"--set=*.cache-from+=type=local,src={self.root}/{stage}"
                for stage in ("printer-rust", "project-rust", "web", "mocks")
            ],
        )
        reporter = ["python3", "-B", "-m", "tools.ci.rwx_results", "Playwright", suite]
        self.assertEqual(commands[-1], [*reporter, "python3", "-B", "-m", "tools.e2e.hosted", "test", suite, project])
        self.assertEqual(cleanup, ["docker", "buildx", "rm", "disposable-builder"])

    def test_each_engine_reports_under_its_own_captain_suite(self) -> None:
        for suite in FULL.sandboxes:
            with self.subTest(suite=suite):
                commands = self.commands(sandbox_task(suite))
                reporter = ["python3", "-B", "-m", "tools.ci.rwx_results", "Playwright", suite]
                self.assertEqual(
                    commands[-2],
                    [*reporter, "python3", "-B", "-m", "tools.e2e.hosted", "test", suite, "prism3d-e2e-images-123"],
                )

    def test_failed_assembly_cannot_start_the_sandbox(self) -> None:
        commands = self.commands(sandbox_task("composed-postgres"), fail="bake")
        self.assertEqual([cmd[4] for cmd in commands if cmd[0] == "python3"], ["bake"])
        self.assertEqual(commands[-1], ["docker", "buildx", "rm", "disposable-builder"])

    def test_only_both_successful_composed_runs_can_pass_the_same_merge(self) -> None:
        receipt = self.root / "receipt"
        values = {}
        for engine in ("sqlite", "postgres"):
            task = sandbox_task(f"composed-{engine}")
            self.commands(task, fail="test")
            self.assertFalse(receipt.exists())
            self.commands(task)
            values[engine.upper()] = receipt.read_text().strip()
            receipt.unlink()
        gate = composed_receipts()
        self.assertEqual(
            gate["env"], {key: "${{ tasks.composed-" + key.lower() + ".values.receipt }}" for key in values}
        )
        for sqlite in ("", "composed-sqlite:stale", values["POSTGRES"], values["SQLITE"]):
            result = run(
                ["bash", "-c", STAND_INS + str(gate["run"])],
                env={**values, "SQLITE": sqlite},
                capture=True,
                check=False,
            )
            self.assertEqual(result.returncode == 0, sqlite == values["SQLITE"])
