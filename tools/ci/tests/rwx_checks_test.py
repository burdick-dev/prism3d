"""Exercise the generated RWX checks without a runner."""

import json
import os
import shutil
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any
from unittest.mock import patch

from tools.ci.changes import FULL, Selection, select
from tools.ci.check_inputs import CHECKS
from tools.ci.check_steps import JOBS, selected_steps
from tools.ci.rwx_checks import check_tasks, run_job
from tools.process import ROOT, ToolError, run


def tasks(plan: Selection) -> dict[str, Any]:
    return {str(task["key"]): task for task in check_tasks(plan)}


class CheckTasks(unittest.TestCase):
    def test_docs_and_migrations_run_their_own_check_without_a_tool_job(self) -> None:
        docs = check_tasks(select(["docs/overview.md"], {}))
        self.assertEqual(
            [(t["key"], t["use"], t["run"]) for t in docs], [("docs", "selection", "python3 -B -m tools.ci.docs")]
        )
        plan = select(["apps/printers/service/migrations/sqlite/0123_example.sql"], {})
        self.assertEqual([(t["key"], t["use"]) for t in check_tasks(plan)], [("migrations", "selection")])

    def test_workflow_lint_python_packaging_tests_and_package_need_docker(self) -> None:
        full = check_tasks(FULL)
        self.assertCountEqual([t["key"] for t in full], ["scripts", "package", "lint", "migrations", "docs"])
        self.assertCountEqual([t["key"] for t in full if t.get("docker")], ["lint", "package", "scripts"])
        self.assertEqual([t["key"] for t in full if t["use"] == ["web-dependencies", "captain"]], ["lint"])
        workflow = tasks(select([".github/workflows/attribution.yml"], {}))["lint"]
        self.assertEqual((workflow["use"], workflow["docker"]), ("selection", True))
        self.assertNotIn("HEAD_SHA", workflow["env"])

    def test_api_lint_without_web_owners_keeps_the_checkout_and_expected_pr_head(self) -> None:
        lint = tasks(select(["apps/filament/service/api/v1.yaml"], {}))["lint"]
        self.assertEqual(lint["use"], ["web-dependencies", "captain"])
        self.assertIs(lint["docker"], False)
        self.assertNotIn("filter", lint)
        self.assertEqual(json.loads(lint["env"]["WEB_OWNERS"]), [])
        self.assertEqual(lint["env"]["HEAD_SHA"], "${{ init.head-sha }}")

    def test_every_tool_check_selects_one_job_with_runnable_commands(self) -> None:
        tool_checks = CHECKS - {"migrations", "docs", "screenshots"}
        self.assertCountEqual([check for job in JOBS.values() for check in job], tool_checks)
        for check in tool_checks:
            with self.subTest(check=check):
                (task,) = check_tasks(Selection(checks=frozenset({check})))
                steps = selected_steps(str(task["key"]), {check}, web=False)
                for step in steps:
                    run(["bash", "-n", "-c", step.command], cwd=ROOT / step.directory)

    def test_missing_unrecognized_or_mismatched_selection_cannot_pass(self) -> None:
        for env in ({}, {"CHECKS": '["python", "unknown"]'}, {"CHECKS": '["workflows"]'}):
            with self.subTest(env=env), patch.dict(os.environ, env, clear=True), self.assertRaises(ToolError):
                run_job("scripts")


# Only the task entry point and web path selector run real Python. Commands outside the
# stand-ins below are unavailable, so a test cannot run Docker or install packages.
STAND_IN = """#!/bin/sh
if [ "$3" = tools.ci.rwx_checks ] || [ "$2" = tools.ci.web_lint ]; then
    exec "$PYTHON" "$@"
fi
{ printf '%s' "$PWD"; printf '\\t%s' "${0##*/}" "$@"; printf '\\n'; } >> "$LOG"
test "${0##*/}" != "$FAIL"
"""


class CheckExecution(unittest.TestCase):
    def execute(self, task: dict[str, Any], *, fail: str = "") -> list[tuple[str, ...]]:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            bash = shutil.which("bash")
            if bash is None:
                self.fail("missing bash")
            (root / "bash").symlink_to(bash)
            for tool in ("sudo", "pipx", "bun", "bunx", "python3", "docker", "curl", "sha256sum", "tar"):
                (root / tool).write_text(STAND_IN)
                (root / tool).chmod(0o755)
            log = root / "commands"
            env = {
                **os.environ,
                **task["env"],
                "PATH": directory,
                "PYTHON": sys.executable,
                "LOG": str(log),
                "FAIL": fail,
            }
            result = run(["bash", "-ec", task["run"]], env=env, cwd=ROOT, check=False, capture=True)
            self.assertEqual(result.returncode, 1 if fail else 0, result.stderr)
            return [tuple(line.split("\t")) for line in log.read_text().splitlines()]

    def test_a_change_to_the_generated_token_document_runs_only_the_token_check(self) -> None:
        scripts = tasks(select(["docs/design/tokens.md"], {}))["scripts"]
        self.assertEqual(scripts["use"], "selection")
        self.assertEqual(self.execute(scripts), [(str(ROOT), "python3", "-m", "tools.design.tokens", "check")])
        self.assertEqual(len(self.execute(scripts, fail="python3")), 1)

    def test_component_budget_compares_to_the_tested_merges_first_parent(self) -> None:
        scripts = tasks(select(["e2e/apps/figma/ratchet.txt"], {}))["scripts"]
        self.assertEqual(
            self.execute(scripts),
            [(str(ROOT), "python3", "-m", "tools.design.components", "check", "--base", "HEAD^1")],
        )

    def test_owner_lint_needs_bun_but_no_second_workspace_install(self) -> None:
        lint = tasks(select(["apps/printers/web/src/page.ts"], {}))["lint"]
        self.assertEqual(lint["use"], "web-dependencies")
        self.assertEqual(
            self.execute(lint),
            [(str(ROOT), "bunx", "--no-install", "biome", "ci", "--error-on-warnings", "apps/printers/web")],
        )

    def test_mixed_lint_runs_actionlint_then_biome_once_before_tests(self) -> None:
        paths = [".github/workflows/site.yml", "apps/printers/web/src/page.ts", "site/src/page.ts"]
        lint = tasks(select(paths, {}))["lint"]
        commands = self.execute(lint)
        self.assertEqual([command[1] for command in commands], ["docker", "bunx", "bun", "bun", "python3"])
        self.assertEqual(commands[1][-2:], ("apps/printers/web", "site"))
        self.assertEqual(self.execute(lint, fail="docker"), commands[:1])

    def test_site_only_pr_checks_types_builds_then_tests_static_output(self) -> None:
        lint = tasks(select(["site/src/pages/index.astro"], {}))["lint"]
        self.assertEqual(lint["use"], ["web-dependencies", "captain"])
        commands = [command[1:] for command in self.execute(lint)]
        self.assertEqual(commands[0], ("bunx", "--no-install", "biome", "ci", "--error-on-warnings", "site"))
        self.assertEqual(commands[1:3], [("bun", "run", "check:site"), ("bun", "run", "build:site")])
        self.assertEqual(commands[3][-3:], ("bun", "test", "site/__tests__"))
        self.assertEqual(self.execute(lint, fail="bun")[-1][1:], ("bun", "run", "check:site"))

    def test_browser_tooling_type_checks_in_e2e_after_its_own_install(self) -> None:
        lint = tasks(select(["e2e/apps/spec.ts"], {}))["lint"]
        self.assertEqual(
            self.execute(lint),
            [
                (str(ROOT), "bunx", "--no-install", "biome", "ci", "--error-on-warnings", "e2e"),
                (
                    str(ROOT),
                    "python3",
                    "-B",
                    "-m",
                    "tools.ci.rwx_results",
                    "Bun",
                    "bun-e2e-benchmarks",
                    "bun",
                    "test",
                    "e2e/benchmarks",
                    "e2e/apps/__tests__",
                ),
                (str(ROOT / "e2e"), "bun", "install", "--frozen-lockfile"),
                (str(ROOT / "e2e"), "bunx", "tsc", "--noEmit", "-p", "."),
            ],
        )

    def test_python_installs_pipx_and_stops_on_a_lint_failure(self) -> None:
        scripts = tasks(select(["tools/ci/rwx_checks.py"], {}))["scripts"]
        self.assertEqual(scripts["use"], ["selection", "rust", "captain"])
        failed = self.execute(scripts, fail="pipx")
        self.assertEqual(failed[1][1:], ("sudo", "apt-get", "install", "-y", "--no-install-recommends", "pipx"))
        self.assertIn(("tar", "-xzf", "helm-v3.19.4-linux-amd64.tar.gz", "linux-amd64/helm"), [c[1:] for c in failed])
        self.assertEqual(failed[-1][1], "pipx")
        self.assertEqual(
            self.execute(scripts)[-1],
            (
                str(ROOT),
                "python3",
                "-B",
                "-m",
                "tools.ci.rwx_results",
                "unittest",
                "unittest-discover",
                "python3",
                "-B",
                "-m",
                "unittest",
                "discover",
                "-s",
                "tools",
                "-t",
                ".",
                "-p",
                "*_test.py",
            ),
        )

    def test_source_ratchet_does_not_need_the_python_test_dependencies(self) -> None:
        scripts = tasks(select(["apps/printers/web/src/page.ts"], {}))["scripts"]
        self.assertEqual(scripts["use"], "selection")
        self.assertNotIn("docker", scripts)
        self.assertEqual(self.execute(scripts), [(str(ROOT), "python3", "-m", "tools.ci.ratchet", "source")])

    def test_only_chart_checks_download_helm_and_a_bad_checksum_blocks_extraction(self) -> None:
        chart = tasks(select(["deploy/compose/filament.settings.yaml"], {}))["package"]
        self.assertEqual([cmd[1] for cmd in self.execute(chart, fail="sha256sum")], ["curl", "sha256sum"])
        self.assertEqual(self.execute(chart)[-1], (str(ROOT), "python3", "-m", "tools.packaging.filament"))
        catalog = tasks(select(["docker/filament-catalog.Dockerfile"], {}))["package"]
        self.assertEqual(self.execute(catalog), [(str(ROOT), "python3", "-m", "tools.packaging.catalog_override")])
