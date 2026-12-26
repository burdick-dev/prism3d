"""Exercise the RWX visual plan, including the handoff between its generated commands."""

import json
import os
import shutil
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from tools.ci.changes import select
from tools.ci.rwx import tasks_for
from tools.ci.rwx_evidence import fingerprint
from tools.e2e.visual import SCREENS
from tools.process import ROOT, output, run

CARD = "apps/printers/web/src/elements/card/card.css"


def visual_plan(paths: list[str], base: str = "first-parent") -> dict[str, Any]:
    return {str(t["key"]): t for t in tasks_for(select(paths, {}), base) if str(t["key"]).startswith("visual-")}


class VisualSelection(unittest.TestCase):
    def test_actual_web_inputs_request_both_renders_and_the_report(self) -> None:
        for path in (
            CARD,
            "apps/filament/web/manifest.json",
            "host/web/workshop/entry.ts",
            "shared/web/foundation-tokens.css",
            "package.json",
            "bun.lock",
        ):
            with self.subTest(path=path):
                tasks = visual_plan(["README.md", path])
                self.assertEqual(set(tasks), {"visual-source", "visual-base", "visual-report"})
                self.assertEqual(tasks["visual-base"]["use"], ["visual-source", "bun"])
                self.assertEqual(tasks["visual-report"]["use"], ["web-dependencies", "visual-base"])
                self.assertIs(tasks["visual-report"]["cache"], False)

    def test_a_web_owner_or_browser_job_without_a_web_edit_does_not_request_a_render(self) -> None:
        for paths in (
            [],
            ["tools/ci/check_inputs.py"],
            ["apps/printers/web/src/__tests__/card.ts", "shared/web/appearance.test.ts"],
            ["host/web/env.d.ts", "apps/printers/web/README.md"],
            ["apps/printers/service/src/web/router.rs"],
            ["apps/printers/help/fleet.md", "e2e/apps/printers/visual.capture.ts"],
            ["crates/contracts/src/machines/usage_v1.rs", "site/src/pages/index.astro"],
        ):
            with self.subTest(paths=paths):
                self.assertEqual(visual_plan(paths), {})

    def test_cached_render_depends_on_base_browser_and_fixtures_not_candidate_styles(self) -> None:
        task = visual_plan([CARD])["visual-base"]
        self.assertTrue(task.get("cache", True))
        baseline = fingerprint(task, [])
        self.assertNotEqual(fingerprint(visual_plan([CARD], "next-base")["visual-base"], []), baseline)
        self.assertEqual(fingerprint(task, [f"100644 blob a\t{CARD}", "100644 blob b\t.git/HEAD"]), baseline)
        for path in (
            "e2e/bun.lock",
            "tools/e2e/visual.py",
            "e2e/apps/printers/visual.capture.ts",
            "apps/filament/web/src/my-spools/__tests__/fixtures.ts",
            "host/web/src/release-manifest.ts",
            "target/visual/main.zip",
        ):
            with self.subTest(path=path):
                self.assertNotEqual(fingerprint(task, [f"100644 blob a\t{path}"]), baseline)


# Only stand in for the external tools. The wrapper, git archive, staged runner and report writer are real.
PLAYWRIGHT = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

sys.path.insert(0, "..")
from tools.e2e.visual import APP_SCREENS

value = (Path(os.environ["PRISM3D_VISUAL_HOST"]) / "fixture").read_text()
for screen in APP_SCREENS[os.environ["PRISM3D_BROWSER_APP"]]:
    out = Path(os.environ["PRISM3D_VISUAL_CAPTURES"], screen)
    out.mkdir(parents=True)
    for profile in ("desktop-light", "phone-dark"):
        record = {"card": {"properties": {"padding": value}, "sources": ["card.css"]}}
        (out / (profile + ".json")).write_text(json.dumps(record))
        (out / (profile + ".png")).write_text(value)
"""


class VisualCommands(unittest.TestCase):
    def setUp(self) -> None:
        self.root = Path(self.enterContext(TemporaryDirectory()))
        for name in (
            "tools/process.py",
            "tools/packaging/checks.py",
            "tools/e2e/visual.py",
            "tools/e2e/visual_report.py",
            "e2e/run-visual.sh",
        ):
            target = self.root / name
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / name, target)
        # The fake browser opens no ports and must not queue behind real sandboxes.
        (self.root / "tools/e2e/sandbox.py").write_text(
            "from tools.process import ROOT\nE2E = ROOT / 'e2e'\ndef take_turn(place): pass\n"
        )
        for name in ("apps/a/web/x", "apps/a/help/x", "host/web/x", "shared/web/x", "site/package.json"):
            path = self.root / name
            path.parent.mkdir(parents=True)
            path.touch()
        for name in ("package.json", "bun.lock"):
            (self.root / name).touch()
        self.fixture = self.root / "e2e/fixture"
        self.fixture.write_text("12px")
        run(["git", "init", "-q"], cwd=self.root)
        run(["git", "add", "."], cwd=self.root)
        git = ["git", "-c", "user.name=Test", "-c", "user.email=test@example.com"]
        run([*git, "commit", "--no-gpg-sign", "-qm", "Base"], cwd=self.root)
        self.sha = output(["git", "rev-parse", "HEAD"], cwd=self.root).strip()
        self.tasks = visual_plan([CARD], self.sha)
        self.binary("bun", "#!/bin/sh\nexit 0\n")
        self.binary("bunx", "#!/bin/sh\nexit 0\n")
        self.binary("e2e/node_modules/.bin/playwright", PLAYWRIGHT)
        self.work = self.root / "target/visual"

    def binary(self, name: str, body: str) -> None:
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(body)
        path.chmod(0o755)

    def execute(self, stage: str, expected: int = 0) -> None:
        task = self.tasks[f"visual-{stage}"]
        env = {**os.environ, **task["env"], "PATH": f"{self.root}:{os.environ['PATH']}"}
        result = run(["bash", "-ec", task["run"]], cwd=self.root, env=env, check=False, capture=True)
        self.assertEqual(result.returncode, expected, result.stderr)

    def test_a_changed_merge_succeeds_and_packages_only_the_review_directory(self) -> None:
        self.fixture.write_text("16px")
        self.execute("source")
        self.execute("base")
        self.execute("report")
        (artifact,) = self.tasks["visual-report"]["outputs"]["artifacts"]
        self.assertEqual(artifact["key"], "visual-report")
        folder = self.root / artifact["path"]
        self.assertEqual({p.name for p in folder.iterdir()}, {"before", "after", "report.json"})
        report = json.loads((folder / "report.json").read_text())
        self.assertEqual(report["base"], self.sha)
        self.assertEqual(len(report["changes"]), 2 * len(SCREENS))
        change = report["changes"][0]
        self.assertEqual((folder / change["before"]).read_bytes(), b"12px")
        self.assertEqual((folder / change["after"]).read_bytes(), b"16px")
        self.assertEqual(change["properties"][0]["description"], "card padding 12px → 16px")

    def test_wrong_base_and_failed_capture_block_the_report_until_recovery(self) -> None:
        self.execute("source")
        self.execute("base")
        receipt = self.work / "before/commit"
        receipt.write_text("wrong")
        self.execute("report", expected=1)
        receipt.write_text(self.sha)
        self.binary("e2e/node_modules/.bin/playwright", "#!/bin/sh\nexit 2\n")
        self.execute("report", expected=1)
        report = self.work / "report/report.json"
        self.assertFalse(report.exists())
        self.binary("e2e/node_modules/.bin/playwright", PLAYWRIGHT)
        self.execute("report")
        self.assertEqual(json.loads(report.read_text())["changes"], [])
