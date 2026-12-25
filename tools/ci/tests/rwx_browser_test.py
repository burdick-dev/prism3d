"""Exercise generated RWX tasks with stand-ins for Bun, Playwright and the sandbox."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.changes import FULL, Selection, select
from tools.ci.rwx_browser import browser_tasks
from tools.process import ToolError, output

STAND_INS = """
record() {
    printf '%s\\t%s' "${PWD##*/}" "${PRISM3D_BARE_APP:-}"
    printf '\\t%s' "$@"
    printf '\\n'
}
bun() { record bun "$@"; }
bunx() { record bunx "$@"; }
python3() { record python3 "$@"; }
"""


def commands(task: dict[str, object]) -> list[list[str]]:
    env = task.get("env", {})
    assert isinstance(env, dict)
    with TemporaryDirectory() as directory:
        root = Path(directory) / "repo"
        (root / "e2e").mkdir(parents=True)
        result = output(["/bin/bash", "-e", "-c", STAND_INS + str(task["run"])], cwd=root, env=env)
    return [line.split("\t") for line in result.splitlines()]


class BrowserTasksTest(unittest.TestCase):
    def test_no_browser_setup_for_non_browser_owners(self) -> None:
        self.assertEqual(browser_tasks(Selection(web=frozenset({"host"}))), [])

    def test_composed_only_uses_the_full_checkout_and_disposable_sandbox_without_web_or_rust(self) -> None:
        setup, *builds, sqlite, workshop, screenshots, gate = browser_tasks(select(["e2e/composed.browser.ts"], {}))
        self.assertEqual(setup["key"], "e2e-dependencies")
        self.assertEqual(setup["use"], ["selection", "bun"])
        self.assertEqual(setup["filter"], ["e2e/package.json", "e2e/bun.lock"])
        self.assertIs(setup["cache"], False)
        self.assertEqual(
            commands(setup),
            [
                ["e2e", "", "bun", "install", "--frozen-lockfile"],
                ["e2e", "", "bunx", "playwright", "install", "--with-deps", "chromium"],
            ],
        )
        self.assertEqual(
            {task["key"] for task in builds},
            {
                "image-cli",
                "image-bases",
                "image-rust-source",
                "image-printer-rust",
                "image-project-rust",
                "image-web",
                "image-mocks",
            },
        )
        inputs = workshop["use"]
        assert isinstance(inputs, list)
        self.assertCountEqual(
            inputs,
            [
                "e2e-dependencies",
                "captain",
                "image-cli",
                "image-printer-rust",
                "image-project-rust",
                "image-web",
                "image-mocks",
            ],
        )
        self.assertNotIn("filter", workshop)
        self.assertNotIn("env", workshop)
        self.assertIs(workshop["docker"], True)
        self.assertIs(workshop["cache"], False)
        self.assertEqual(workshop["outputs"], {"filesystem": False})
        self.assertEqual(workshop["timeout"], "60m")
        self.assertEqual(workshop["key"], "composed-postgres")
        self.assertEqual(sqlite["key"], "composed-sqlite")
        self.assertEqual(sqlite["use"], inputs)
        self.assertIs(sqlite["cache"], False)
        self.assertEqual(screenshots["key"], "screenshots")
        self.assertEqual(screenshots["use"], inputs)
        self.assertIs(screenshots["cache"], False)
        self.assertEqual(gate["key"], "workshop-receipts")
        self.assertIs(gate["cache"], False)

    def test_printers_only_builds_one_release_for_both_engines_and_omits_projects(self) -> None:
        plan = select(["e2e/printers-controls.owner.browser.ts"], {})
        tasks = {task["key"]: task for task in browser_tasks(plan)}
        self.assertEqual(
            set(tasks),
            {
                "e2e-dependencies",
                "image-cli",
                "image-bases",
                "image-rust-source",
                "image-printer-rust",
                "image-web",
                "image-mocks",
                "printers-web",
                "printers-sqlite",
                "printers-postgres",
            },
        )
        self.assertEqual(tasks["printers-web"]["use"], ["web-dependencies"])
        filters = tasks["printers-web"]["filter"]
        assert isinstance(filters, list)
        self.assertLessEqual({"apps/help/web", "apps/printers/web", "apps/settings/web"}, set(filters))
        self.assertNotIn("apps/projects/web", filters)
        for engine in ("sqlite", "postgres"):
            task = tasks[f"printers-{engine}"]
            self.assertIs(task["cache"], False)
            uses = task["use"]
            assert isinstance(uses, list)
            self.assertCountEqual(
                uses,
                [
                    "e2e-dependencies",
                    "captain",
                    "image-cli",
                    "image-printer-rust",
                    "image-web",
                    "image-mocks",
                    "printers-web",
                ],
            )

    def test_owner_only_pairs_share_their_builds_without_scheduling_unrelated_images(self) -> None:
        for app, stages in (
            ("filament", {"image-filament-rust", "image-web"}),
            ("projects", {"image-project-rust", "image-projects-fixture-rust", "image-web"}),
        ):
            with self.subTest(app=app):
                plan = select([f"e2e/{app}-example.owner.browser.ts"], {})
                tasks = {task["key"]: task for task in browser_tasks(plan)}
                self.assertEqual(
                    set(tasks),
                    {
                        "e2e-dependencies",
                        "image-cli",
                        "image-bases",
                        "image-rust-source",
                        *stages,
                        f"{app}-sqlite",
                        f"{app}-postgres",
                    },
                )
                for engine in ("sqlite", "postgres"):
                    task = tasks[f"{app}-{engine}"]
                    self.assertIs(task["cache"], False)
                    uses = task["use"]
                    assert isinstance(uses, list)
                    self.assertCountEqual(uses, ["e2e-dependencies", "captain", "image-cli", *stages])

    def test_each_selected_app_builds_its_publication_and_runs_its_browser_projects(self) -> None:
        standalone = ["e2e", "", "bunx", "playwright", "test", "-c", "apps.config.ts", "--workers=2"]
        contracts = ["e2e", "", "bunx", "playwright", "test", "-c", "contracts.config.ts", "--workers=2"]
        host = ["bun", "run", "--filter", "@prism3d/host", "build"]
        expected = {
            "filament": [
                standalone,
                ["repo", "", *host],
                ["e2e", "", "bunx", "playwright", "test", "-c", "bare-host.filament.config.ts", "--workers=2"],
                [*contracts, "--project=filament-*"],
            ],
            "help": [standalone],
            "printers": [standalone, [*contracts, "--project=printers-*"]],
            "production": [["repo", "production", *host], standalone],
            "projects": [standalone, [*contracts, "--project=projects-*"]],
            "settings": [standalone, [*contracts, "--project=*-settings-stand-in"]],
        }
        tasks = [task for task in browser_tasks(FULL) if str(task["key"]).startswith("browser-")]
        self.assertEqual(
            [task["key"] for task in tasks],
            [f"browser-{app}" for app in expected],
        )
        for app, task in zip(expected, tasks, strict=True):
            with self.subTest(app=app):
                self.assertEqual(task["use"], ["web-dependencies", "e2e-dependencies", "captain"])
                self.assertEqual(task["env"], {"PRISM3D_BROWSER_APP": app})
                build = ["repo", "", "bun", "run", "--cwd", f"apps/{app}/web", "build"]
                actual = commands(task)
                suites = []
                for index, invocation in enumerate(actual):
                    if invocation[2] == "python3":
                        self.assertEqual(invocation[3:7], ["-B", "-m", "tools.ci.rwx_results", "Playwright"])
                        suites.append(invocation[7])
                        actual[index] = ["e2e", "", *invocation[8:]]
                self.assertEqual(len(set(suites)), len(suites))
                self.assertEqual(actual, [build, *expected[app]])

    def test_filament_browser_alone_includes_shared_inputs_settings_and_invoice_fixtures(self) -> None:
        _, task = browser_tasks(select(["e2e/apps/filament/invoice.browser.ts"], {}))
        self.assertEqual(task["key"], "browser-filament")
        inputs = task["filter"]
        assert isinstance(inputs, list)
        self.assertLessEqual(
            {
                "e2e",
                "host/web",
                "shared/web",
                "apps/filament/web",
                "apps/settings/web",
                "crates/filament/tests/fixtures/invoices",
            },
            set(inputs),
        )

    def test_rejects_unknown_app_and_local_only_sandbox(self) -> None:
        for plan in (Selection(browser=frozenset({"host"})), Selection(composed=("mixed",))):
            with self.subTest(plan=plan), self.assertRaises(ToolError):
                browser_tasks(plan)
