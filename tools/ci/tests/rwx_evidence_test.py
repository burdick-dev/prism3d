"""The uncached RWX coverage task validates every producer, including reused outputs."""

import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.changes import Selection
from tools.ci.rwx import tasks_for
from tools.ci.rwx_evidence import RECEIPT, bind_inputs, check, fingerprint
from tools.process import ROOT, ToolError, run


class OwnerEvidence(unittest.TestCase):
    def test_key_includes_tools_commands_engine_profile_and_fixture_but_not_review_notes(self) -> None:
        tasks = tasks_for(Selection(service=frozenset({"printers"}), web=frozenset({"printers"})))
        rust = next(t for t in tasks if t["key"] == "rust-printers")
        web = next(t for t in tasks if t["key"] == "web-printers")
        for producer, paths in (
            (
                rust,
                [
                    "Cargo.lock",
                    "apps/printers/service/src/lib.rs",
                    "observations/service/src/lib.rs",
                    "observations/service/tests/history.rs",
                    "observations/service/migrations/sqlite/0001_history.sql",
                    "rust-toolchain.toml",
                    "tools/ci/rust_postgres.py",
                    "tools/ci/rust_owners.py",
                    "crates/test-support/rustfs-image.txt",
                    "e2e/fixtures/inbox/hook.3mf",
                ],
            ),
            (web, ["bun.lock", "apps/printers/web/package.json", "shared/web/src/index.ts"]),
        ):
            baseline = fingerprint(producer, [])
            for path in [*paths, ".rwx/benchmark.yml", "tools/ci/rwx_evidence.py"]:
                with self.subTest(path=path):
                    entry = f"100644 blob old\t{path}"
                    self.assertNotEqual(
                        fingerprint(producer, [entry]), fingerprint(producer, [entry.replace("old", "new")])
                    )
            self.assertEqual(fingerprint(producer, ["100644 blob changed\tdocs/review.md"]), baseline)
            self.assertNotEqual(fingerprint({**producer, "run": "other"}, []), baseline)
            self.assertNotEqual(fingerprint({**producer, "env": {"profile": "other"}}, []), baseline)
        self.assertEqual(fingerprint(web, []), fingerprint(web, ["100644 blob other\tapps/projects/web/private.ts"]))

    def test_missing_extra_mutated_and_symlinked_files_do_not_verify(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            with self.assertRaises(ToolError):
                check("record", "key", root)
            report = root / "lcov.info"
            report.write_text("measured")
            with self.assertRaises(ToolError):
                check("verify", "key", root)
            check("record", "key", root)
            check("verify", "key", root)
            with self.assertRaises(ToolError):
                check("verify", "different", root)
            extra = root / "extra"
            extra.write_text("unselected")
            with self.assertRaises(ToolError):
                check("verify", "key", root)
            extra.unlink()
            report.write_text("tampered")
            with self.assertRaises(ToolError):
                check("verify", "key", root)
            report.unlink()
            with self.assertRaises(ToolError):
                check("verify", "key", root)
            report.symlink_to(root / RECEIPT)
            with self.assertRaises(ToolError):
                check("verify", "key", root)

    def test_a_failed_or_cancelled_command_cannot_seal_partial_output(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            for status in (1, 143, 0):
                tasks = tasks_for(Selection(web=frozenset({"printers"})))
                producer = next(t for t in tasks if t["key"] == "web-printers")
                producer["run"] = (
                    'mkdir -p "$RWX_ARTIFACTS/web-inputs"\n'
                    'echo raw > "$RWX_ARTIFACTS/web-inputs/file"\n'
                    f"(exit {status})"
                )
                with patch("tools.ci.rwx_evidence.output", return_value="100644 blob ab\tbun.lock\0"):
                    bind_inputs(tasks)
                env = {**os.environ, "RWX_ARTIFACTS": str(root), "PYTHONPATH": str(ROOT)}
                result = run(["bash", "-c", str(producer["run"])], cwd=root, env=env, capture=True, check=False)
                self.assertEqual(result.returncode, status, result.stderr)
                self.assertEqual((root / "web-inputs" / RECEIPT).exists(), status == 0)
            coverage = next(t for t in tasks if t["key"] == "coverage")
            self.assertIs(coverage["cache"], False)
