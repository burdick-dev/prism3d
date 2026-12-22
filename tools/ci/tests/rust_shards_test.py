import subprocess
import tempfile
import unittest
from pathlib import Path
from typing import Any

from tools.ci.rust_shards import (
    SHARDS,
    AmbiguousSelectorError,
    MissingInputError,
    TargetMismatchError,
    UnhandledTargetError,
    coverage_inputs,
    export_maps,
    plan,
    selectors,
    verify,
)


def package(name: str, *tests: str) -> dict[str, Any]:
    return {
        "id": name,
        "name": name,
        "targets": [
            {"kind": ["lib"], "name": name, "test": True},
            {"kind": ["custom-build"], "name": "build-script-build", "test": False},
            *[{"kind": ["test"], "name": test, "test": True} for test in tests],
        ],
    }


class RustShards(unittest.TestCase):
    def setUp(self) -> None:
        self.packages = [
            package("prism3d", "camera"),
            package("filament-service", "inventory", "public_api", "new_target"),
            package("project-service", "library"),
            package("new-crate", "another_test"),
        ]
        self.packages[0]["targets"].append({"kind": ["bin"], "name": "prism3d", "test": True})

    def test_cargo_selectors_cover_each_target_once_including_new_targets(self) -> None:
        groups = plan(self.packages)
        self.assertEqual(set(groups), set(SHARDS))
        flags = [selectors(groups[name]) for name in SHARDS]
        for flag in ["--lib", "--bins"]:
            self.assertEqual(sum(args.count(flag) for args in flags), 1)
        selected = [args[i + 1] for args in flags for i, arg in enumerate(args) if arg == "--test"]
        self.assertCountEqual(selected, ["camera", "inventory", "public_api", "new_target", "library", "another_test"])
        self.assertFalse(any("--tests" in args or not args for args in flags))

    def test_ambiguous_workspace_selector_cannot_run_on_two_shards(self) -> None:
        with self.assertRaises(AmbiguousSelectorError) as raised:
            plan([*self.packages, package("other", "camera")])
        self.assertEqual(raised.exception.name, "camera")

    def test_only_the_two_measured_prism3d_targets_move_to_filament(self) -> None:
        groups = plan(
            [
                package("prism3d", "ai_chatgpt", "ai_providers", "ai_new", "camera"),
                package("filament-service", "inventory"),
            ]
        )
        self.assertEqual(
            selectors(groups["filament"]), ["--test", "ai_chatgpt", "--test", "ai_providers", "--test", "inventory"]
        )
        self.assertEqual(selectors(groups["prism3d"]), ["--test", "ai_new", "--test", "camera"])

    def test_new_filament_targets_stay_with_inventory_and_unit_tests_run_only_on_interfaces(self) -> None:
        groups = plan(self.packages)
        self.assertEqual(selectors(groups["filament"]), ["--test", "inventory", "--test", "new_target"])
        self.assertEqual(selectors(groups["interfaces"]), ["--lib", "--bins", "--test", "public_api"])

    def test_unexpected_target_kind_is_not_silently_skipped(self) -> None:
        self.packages[0]["targets"].append({"kind": ["example"], "name": "demo", "test": True})
        with self.assertRaises(UnhandledTargetError) as raised:
            plan(self.packages)
        self.assertEqual((raised.exception.kind, raised.exception.name), ("example", "demo"))

    def test_reject_missing_or_duplicate_test_executables(self) -> None:
        targets = next(iter(plan(self.packages).values()))
        verify(targets, list(targets))
        for actual in [[], list(targets) * 2]:
            with self.assertRaises(TargetMismatchError):
                verify(targets, actual)

    def test_failed_conversion_fails_the_shard_even_if_other_maps_succeed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            converter = directory / "llvm-cov"
            converter.write_text('#!/bin/sh\n[ "$2" != broken ] || exit 1\nprintf "%s" "$2" > "$4"\n')
            converter.chmod(0o755)
            with self.assertRaises(subprocess.CalledProcessError):
                export_maps(converter, ["first", "broken", "last"], directory)
            self.assertEqual((directory / "0.map").read_text(), "first")

    def test_no_partial_report_if_an_artifact_or_coverage_input_is_missing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in SHARDS:
                directory = root / name
                directory.mkdir()
                (directory / "0.map").write_bytes(b"mapping")
                (directory / "1.profraw").write_bytes(b"profile")
            maps, profiles = coverage_inputs(root)
            self.assertEqual((len(maps), len(profiles)), (4, 4))
            for item in ["0.map", "1.profraw"]:
                path = root / SHARDS[0] / item
                path.write_bytes(b"")
                with self.assertRaises(MissingInputError) as raised:
                    coverage_inputs(root)
                self.assertEqual(raised.exception.shard, SHARDS[0])
                path.write_bytes(b"data")
            (root / SHARDS[0]).rename(root / "unexpected")
            with self.assertRaises(MissingInputError):
                coverage_inputs(root)
