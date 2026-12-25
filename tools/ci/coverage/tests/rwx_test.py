"""The required PR verdict uses the tested tree's LCOV, not an Actions or Codecov PR verdict."""

import json
import os
import unittest
from contextlib import chdir
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.changes import Selection
from tools.ci.coverage.codecov import ProjectBelowTargetError
from tools.ci.coverage.file_floors import FileFloorsError
from tools.ci.coverage.rwx import evaluate
from tools.ci.rwx import tasks_for
from tools.ci.rwx_owners import coverage_task
from tools.process import ROOT, ToolError, output, run

SOURCE = "apps/printers/web/src/changes.ts"
SECOND = "apps/projects/web/src/untouched.ts"


def lcov(path: str, hits: int) -> str:
    lines = [f"DA:{n},{int(n <= hits)}" for n in range(1, 101)]
    return "\n".join([f"SF:{path}", *lines, "end_of_record", ""])


class RequiredCoverage(unittest.TestCase):
    def setUp(self) -> None:
        directory = Path(self.enterContext(TemporaryDirectory()))
        self.enterContext(chdir(directory))
        self.enterContext(patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": ""}))
        run(["git", "init", "-q", "-b", "main"])
        run(["git", "config", "user.name", "Test"])
        run(["git", "config", "user.email", "test@example.com"])
        self.flags = ["printers-web", "projects-web"]
        config = json.loads(output(["yq", "-o=json", ".", ROOT / "codecov.yml"]))
        config["flags"] = {key: config["flags"][key] for key in self.flags}
        Path("codecov.yml").write_text(json.dumps(config))
        for name in (SOURCE, SECOND):
            Path(name).parent.mkdir(parents=True)
            Path(name).write_text("".join(f"line {n}\n" for n in range(1, 101)))
        self.base = self.commit("Base")
        run(["git", "switch", "-qc", "topic"])
        self.reports = directory / "reports"
        self.reports.mkdir()
        self.first = self.reports / "printers-web.lcov"
        self.second = self.reports / "projects-web.lcov"
        self.first.write_text(lcov(SOURCE, 100))
        self.second.write_text(lcov(SECOND, 100))
        self.root = directory / "baseline"
        self.enterContext(patch("urllib.request.urlopen", side_effect=AssertionError("gate used the network")))

    def commit(self, label: str) -> str:
        run(["git", "add", "apps", "codecov.yml"])
        run(["git", "commit", "--no-gpg-sign", "-qm", label])
        return output(["git", "rev-parse", "HEAD"]).strip()

    def merge(self, start: int, *, rename: str = "") -> dict[str, str]:
        path = Path(SOURCE)
        lines = path.read_text().splitlines(keepends=True)
        path.write_text("".join(lines[:start] + [f"changed {n}\n" for n in range(start, 100)]))
        if rename:
            path.rename(rename)
        head = self.commit("Candidate")
        run(["git", "switch", "-q", "main"])
        run(["git", "merge", "--no-ff", "--no-gpg-sign", "-qm", "Merge", head])
        return {
            "GITHUB_SHA": output(["git", "rev-parse", "HEAD"]).strip(),
            "HEAD_SHA": head,
            "BASELINE_DIR": str(self.root),
            "COVERAGE_OWNERS": json.dumps(self.flags),
            "REPORTS_DIR": str(self.reports),
        }

    def baseline(self, hits: int, other: int, sha: str | None = None) -> None:
        reports = self.root / "reports"
        reports.mkdir(parents=True, exist_ok=True)
        (self.root / "commit").write_text(f"{sha or self.base}\n")
        (reports / self.first.name).write_text(lcov(SOURCE, hits))
        (reports / self.second.name).write_text(lcov(SECOND, other))
        paths = [f"reports/{flag}.lcov" for flag in self.flags]
        (self.root / "checksums").write_text(output(["sha256sum", "commit", *paths], cwd=self.root))

    def test_exact_patch_target_and_no_network_for_full_high_coverage(self) -> None:
        env = self.merge(80)
        self.first.write_text(lcov(SOURCE, 99))
        evaluate(env)
        self.first.write_text(lcov(SOURCE, 98))
        with self.assertRaisesRegex(ToolError, "patch"):
            evaluate(env)

    def test_partial_project_replaces_selected_owner_and_uses_exact_omitted_files(self) -> None:
        env = self.merge(99)
        env["COVERAGE_OWNERS"] = '["printers-web"]'
        self.second.unlink()
        with self.assertRaises(ToolError):
            evaluate(env)
        self.baseline(10, 90)
        evaluate(env)
        self.baseline(100, 89)
        with self.assertRaises(ProjectBelowTargetError):
            evaluate(env)

    def test_a_new_owner_needs_fresh_coverage_but_no_report_on_the_first_parent(self) -> None:
        new = Path("apps/help/web/src/page.ts")
        new.parent.mkdir(parents=True)
        new.write_text("new\n" * 100)
        config = json.loads(Path("codecov.yml").read_text())
        config["flags"]["help-web"] = {"paths": ["apps/help/web/src/"], "carryforward": True}
        Path("codecov.yml").write_text(json.dumps(config))
        env = self.merge(100)
        self.baseline(100, 100)
        self.first.unlink()
        self.second.unlink()
        env["COVERAGE_OWNERS"] = '["help-web"]'
        with self.assertRaises(ToolError):
            evaluate(env)
        (self.reports / "help-web.lcov").write_text(lcov(str(new), 100))
        evaluate(env)

    def test_main_assembly_feeds_the_partial_gate_without_an_upload(self) -> None:
        env = self.merge(99)
        run(["git", "switch", "--detach", "-q", self.base])
        task = coverage_task(Selection(web=frozenset({"printers", "projects"})), main=True)
        settings = task["env"]
        assert isinstance(settings, dict)
        inputs = {**os.environ, **settings, "PYTHONPATH": str(ROOT)}
        for owner, path in (("printers", SOURCE), ("projects", SECOND), ("release", SOURCE)):
            name = "release" if owner == "release" else f"{owner}-web"
            directory = Path.cwd() / "artifacts" / name
            directory.mkdir(parents=True)
            (directory / "lcov.info").write_text(lcov(path, 100))
            inputs[f"WEB_{owner.upper()}"] = str(directory.parent)
        run(["bash", "-ec", str(task["run"])], env=inputs, capture=True)
        run(["git", "switch", "--detach", "-q", env["GITHUB_SHA"]])
        self.second.unlink()
        evaluate({**env, "COVERAGE_OWNERS": '["printers-web"]'})

    def test_same_content_rename_has_no_patch_but_keeps_relative_floor(self) -> None:
        new = "apps/printers/web/src/renamed page.ts"
        env = self.merge(100, rename=new)
        self.first.write_text(lcov(new, 93))
        self.baseline(93, 100)
        evaluate(env)
        self.baseline(94, 100)
        with self.assertRaises(FileFloorsError):
            evaluate(env)

    def test_missing_current_measurement_or_unselected_change_is_not_carried(self) -> None:
        env = self.merge(99)
        self.first.write_text(lcov("apps/printers/web/src/different.ts", 100))
        with self.assertRaises(FileFloorsError):
            evaluate(env)
        self.first.unlink()
        env["COVERAGE_OWNERS"] = '["projects-web"]'
        self.baseline(100, 100)
        with self.assertRaises(ToolError):
            evaluate(env)

    def test_wrong_head_and_duplicate_line_evidence_are_rejected(self) -> None:
        env = self.merge(98)
        with self.assertRaises(ToolError):
            evaluate({**env, "HEAD_SHA": self.base})
        self.first.write_text(lcov(SOURCE, 100).replace("DA:2,1", "DA:1,1"))
        with self.assertRaises(ToolError):
            evaluate(env)

    def test_the_generated_uncached_gate_fails_the_run_on_a_bad_patch(self) -> None:
        env = self.merge(80)
        tasks = tasks_for(Selection(web=frozenset({"printers", "projects"})))
        gate = next(t for t in tasks if t["key"] == "coverage-gate")
        self.assertIs(gate["cache"], False)
        self.assertEqual(gate["use"], "selection")
        settings = gate["env"]
        assert isinstance(settings, dict)
        self.assertCountEqual(json.loads(settings["COVERAGE_OWNERS"]), self.flags)
        command = ["bash", "-ec", str(gate["run"])]
        inputs = {
            **os.environ,
            **settings,
            "HEAD_SHA": env["HEAD_SHA"],
            "REPORTS_DIR": str(self.reports),
            "PYTHONPATH": str(ROOT),
        }
        run(command, env=inputs, capture=True)
        self.first.write_text(lcov(SOURCE, 98))
        self.assertNotEqual(run(command, env=inputs, capture=True, check=False).returncode, 0)

    def test_partial_gate_rejects_wrong_base_mutation_and_incomplete_set(self) -> None:
        env = self.merge(99)
        env["COVERAGE_OWNERS"] = '["printers-web"]'
        self.second.unlink()
        self.baseline(100, 100, env["HEAD_SHA"])
        with self.assertRaisesRegex(ToolError, "first parent"):
            evaluate(env)
        self.baseline(100, 100)
        omitted = self.root / "reports" / self.second.name
        omitted.write_text(lcov(SECOND, 99))
        with self.assertRaisesRegex(ToolError, "checksums"):
            evaluate(env)
        omitted.unlink()
        with self.assertRaisesRegex(ToolError, "missing"):
            evaluate(env)

    def test_new_source_needs_ninety_five_percent_without_a_baseline(self) -> None:
        new = "apps/printers/web/src/new.ts"
        Path(new).write_text("new\n" * 100)
        env = self.merge(100)
        self.first.write_text(lcov(SOURCE, 100) + lcov(new, 95))
        evaluate(env)
        self.first.write_text(lcov(SOURCE, 100) + lcov(new, 94))
        with self.assertRaises(FileFloorsError):
            evaluate(env)
