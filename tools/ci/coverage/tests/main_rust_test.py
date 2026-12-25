"""Exercise Main's two engine jobs and the exact inputs to their shared LLVM report."""

import tempfile
import unittest
from collections.abc import Sequence
from pathlib import Path
from unittest.mock import patch

from tools.ci import rust_owners
from tools.ci.coverage import main_rust
from tools.ci.rust_owners import Target
from tools.process import ToolError


class MainRust(unittest.TestCase):
    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.executions: list[tuple[list[str], dict[str, str]]] = []
        self.packages = rust_owners.workspace_packages()

    def build(self, command: list[str], targets: Sequence[Target], env: dict[str, str]) -> dict[str, Target]:
        del env
        # Independently enumerate the workspace's test=true inventory for the actual package flags.
        expected = [
            (package["id"], tuple(target["kind"]), target["name"])
            for package in self.packages
            if "--workspace" in command or package["name"] in command
            for target in package["targets"]
            if target["test"]
        ]
        self.assertCountEqual(targets, expected)
        return {str(index): target for index, target in enumerate(expected)}

    def execute(self, command: list[str], *, env: dict[str, str]) -> None:
        self.executions.append((command, {k: v for k, v in env.items() if k.endswith("_TEST_ENGINE")}))
        directory = Path(env["LLVM_PROFILE_FILE"]).parent
        (directory / "1.profraw").write_bytes(b"profile")
        (directory / "2.profraw").write_bytes(b"profile")

    def export(self, _cov: Path, binaries: Sequence[str], directory: Path) -> None:
        for binary in binaries:
            (directory / f"{binary}.map").write_bytes(b"map")

    def collect(self) -> None:
        with (
            patch.object(rust_owners, "workspace_packages", return_value=self.packages),
            patch.object(rust_owners, "output", return_value=""),
            patch.object(rust_owners, "build_tests", side_effect=self.build),
            patch.object(rust_owners, "export_maps", side_effect=self.export),
            patch.object(main_rust, "run", side_effect=self.execute),
        ):
            for engine in ("postgres", "sqlite"):
                main_rust.collect(engine, self.root / f"rust-inputs-{engine}")

    def test_workspace_feature_unification_and_each_sqlite_scope_are_preserved(self) -> None:
        self.collect()
        cargo = ["cargo", "test", "--locked", "--tests"]
        postgres = {
            f"{owner}_TEST_ENGINE": "postgres" for owner in ("MACHINES", "HOST", "FILAMENT", "PROJECTS", "PRODUCTION")
        }
        host = ["prism3d-host", "prism3d-host-db", "prism3d-identity", "prism3d-ai", "prism3d-home-assistant"]
        self.assertEqual(
            self.executions,
            [
                ([*cargo, "--workspace"], postgres),
                ([*cargo, "-p", "printer-service", "-p", "prism3d"], {"MACHINES_TEST_ENGINE": "sqlite"}),
                ([*cargo, "-p", "filament-service"], {"FILAMENT_TEST_ENGINE": "sqlite"}),
                ([*cargo, *(arg for pkg in host for arg in ("-p", pkg))], {"HOST_TEST_ENGINE": "sqlite"}),
                ([*cargo, "-p", "project-service"], {"PROJECTS_TEST_ENGINE": "sqlite"}),
                ([*cargo, "-p", "production-service"], {"PRODUCTION_TEST_ENGINE": "sqlite"}),
            ],
        )
        with patch.object(rust_owners, "run") as llvm:
            main_rust.report(self.root)
        self.assertEqual(llvm.call_args.args[0].count("--object"), len(list(self.root.rglob("*.map"))))

    def test_each_pass_is_required_even_when_all_owners_are_present_in_the_workspace(self) -> None:
        self.collect()
        self.enterContext(patch.object(rust_owners, "merge_profiles", side_effect=AssertionError("unexpected merge")))
        for name in ("postgres", "machines", "filament", "host", "projects", "production"):
            engine = "postgres" if name == "postgres" else "sqlite"
            directory = self.root / f"rust-inputs-{engine}" / "passes" / name
            moved = directory.rename(directory.parent / "unselected")
            with self.subTest(name=name), self.assertRaises(rust_owners.ArtifactSetMismatchError) as raised:
                main_rust.report(self.root)
            self.assertEqual(raised.exception.missing, {name})
            moved.rename(directory)

    def test_a_lost_or_unexpected_input_refuses_the_whole_report(self) -> None:
        self.collect()
        self.enterContext(patch.object(rust_owners, "merge_profiles", side_effect=AssertionError("unexpected merge")))
        directory = self.root / "rust-inputs-postgres" / "passes" / "postgres"
        for item in ("0.map", "1.profraw"):
            path = directory / item
            content = path.read_bytes()
            path.unlink()
            with self.subTest(item=item), self.assertRaises(ToolError):
                main_rust.report(self.root)
            path.write_bytes(content)
        (directory / "extra.map").write_bytes(b"unexpected")
        with self.assertRaises(ToolError):
            main_rust.report(self.root)
