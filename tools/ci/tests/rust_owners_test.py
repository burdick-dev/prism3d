import json
import tempfile
import unittest
from collections import Counter
from contextlib import nullcontext
from itertools import pairwise
from pathlib import Path
from typing import Any
from unittest.mock import patch

from tools.ci.rust_owners import (
    LINT_PACKAGES,
    RUST_LANES,
    ArtifactSetMismatchError,
    MissingInputError,
    PackageOwnershipError,
    PlanError,
    TargetMismatchError,
    build_tests,
    coverage_inputs,
    export_maps,
    lint_owners,
    main,
    plan,
    report,
    test_owner,
    workspace_packages,
)
from tools.process import ToolError


def target(kind: str, name: str, *, test: bool = True) -> dict[str, Any]:
    return {"kind": [kind], "name": name, "test": test}


def package(name: str, *targets: dict[str, Any]) -> dict[str, Any]:
    return {"id": name, "name": name, "targets": [target("lib", name), *targets]}


def artifact(package_id: str, kind: str, name: str, *, test: bool = True) -> dict[str, Any]:
    return {
        "reason": "compiler-artifact",
        "package_id": package_id,
        "target": target(kind, name),
        "profile": {"test": test},
        "executable": f"{package_id}/{name}",
    }


class OwnerPlan(unittest.TestCase):
    def setUp(self) -> None:
        self.storage = self.enterContext(
            patch(
                "tools.ci.rust_owners.job_rustfs",
                side_effect=lambda env: nullcontext({**env, "PRISM3D_TEST_RUSTFS": "bucket-host"}),
            )
        )
        self.server = self.enterContext(
            patch(
                "tools.ci.rust_owners.job_postgres",
                side_effect=lambda env: nullcontext({**env, "PRISM3D_TEST_POSTGRES": "owned"}),
            )
        )
        self.packages = [package(name) for names in LINT_PACKAGES.values() for name in names]
        for pkg in self.packages:
            if pkg["name"] == "prism3d":
                pkg["targets"].extend([target("bin", "prism3d"), target("test", "camera"), target("test", "health")])
            elif pkg["name"] == "filament-service":
                pkg["targets"].extend(
                    [target("test", "health"), target("test", "printers"), target("example", "demo", test=False)]
                )
            elif pkg["name"] == "prism3d-ai":
                pkg["targets"].append(target("test", "new_target"))
            elif pkg["name"] == "project-service":
                pkg["targets"].append(target("test", "library"))

    def test_all_targets_of_each_package_follow_its_owner_including_shared_test_names(self) -> None:
        groups = plan(self.packages)
        self.assertEqual(set(groups), RUST_LANES)
        self.assertEqual(groups["printers"], [("printer-service", ("lib",), "printer-service")])
        self.assertCountEqual(
            groups["prism3d"],
            [
                ("prism3d", ("lib",), "prism3d"),
                ("prism3d", ("bin",), "prism3d"),
                ("prism3d", ("test",), "camera"),
                ("prism3d", ("test",), "health"),
            ],
        )
        self.assertCountEqual(
            groups["filament"],
            [
                ("filament", ("lib",), "filament"),
                ("filament-service", ("lib",), "filament-service"),
                ("filament-service", ("test",), "health"),
                ("filament-service", ("test",), "printers"),
            ],
        )
        self.assertIn(("prism3d-ai", ("test",), "new_target"), groups["host"])
        self.assertIn(("prism3d-snapshots", ("lib",), "prism3d-snapshots"), groups["shared"])
        self.assertIn(("prism3d-observations", ("lib",), "prism3d-observations"), groups["shared"])
        self.assertEqual(sum(len(groups[owner]) for owner in LINT_PACKAGES), 26)

    def test_the_real_workspace_has_distinct_owner_and_composition_targets(self) -> None:
        groups = plan(workspace_packages())
        self.assertTrue(groups["printers"])
        self.assertIn("bambu", {key[2] for key in groups["prism3d"]})
        self.assertIn("installation_snapshots", {key[2] for key in groups["prism3d"]})
        self.assertIn("prism3d_snapshots", {key[2] for key in groups["shared"]})
        self.assertIn("prism3d_observations", {key[2] for key in groups["shared"]})
        self.assertEqual([key[2] for key in groups["filament-machines"]], ["printers"])
        self.assertEqual([key[2] for key in groups["projects-production"]], ["library"])

    def test_a_removed_peer_executable_fails_planning(self) -> None:
        filament = next(p for p in self.packages if p["name"] == "filament-service")
        filament["targets"].remove(target("test", "printers"))
        with self.assertRaises(PlanError):
            plan(self.packages)

    def test_unowned_and_removed_packages_fail_even_if_no_target_is_testable(self) -> None:
        packages = [p for p in self.packages if p["name"] != "project-service"]
        with self.assertRaises(PackageOwnershipError) as raised:
            plan([*packages, {"id": "new", "name": "new", "targets": []}])
        self.assertEqual(raised.exception.unowned, {"new"})
        self.assertEqual(raised.exception.absent, {"project-service"})

    def test_a_feature_gated_or_duplicate_executable_cannot_pass_build_verification(self) -> None:
        expected = plan(self.packages)["filament"]
        lib = artifact("filament", "lib", "filament")
        service = artifact("filament-service", "lib", "filament-service")
        integration = artifact("filament-service", "test", "health")
        peer = artifact("filament-service", "test", "printers")
        changed = Counter({("filament-service", ("test",), "health"): 1})
        for artifacts, missing, unexpected in [
            ([lib, service, peer], changed, Counter()),
            ([lib, service, peer, integration, integration], Counter(), changed),
        ]:
            with (
                self.subTest(missing=missing, unexpected=unexpected),
                patch("tools.ci.rust_owners.output", return_value=json_lines(artifacts)),
                self.assertRaises(TargetMismatchError) as raised,
            ):
                build_tests(["cargo", "test"], expected, {})
            self.assertEqual(raised.exception.missing, missing)
            self.assertEqual(raised.exception.unexpected, unexpected)

    def test_storage_keeps_registry_enabled_for_test_and_lint(self) -> None:
        pkg = next(p for p in self.packages if p["name"] == "prism3d-storage")
        pkg["targets"].extend(target("test", name) for name in ("admin", "filesystem", "registry", "writes"))
        with (
            tempfile.TemporaryDirectory() as tmp,
            patch("tools.ci.rust_owners.workspace_packages", return_value=self.packages),
            patch("tools.ci.rust_owners.output", side_effect=["", "/toolchain/lib"]),
            patch("tools.ci.rust_owners.run") as command,
            patch("tools.ci.rust_owners.run_test", return_value=0) as tests,
            patch("tools.ci.rust_owners.build_tests", return_value=["storage-binary"]) as build,
            patch("tools.ci.rust_owners.export_maps") as maps,
        ):
            root = Path(tmp)
            test_owner("storage", root)
            lint_owners(["storage", "production"])
            args = ["--locked", "-p", "prism3d-storage", "--features", "prism3d-storage/registry"]
            self.assertEqual(
                [tests.call_args.args[0], *(call.args[0] for call in command.call_args_list)],
                [
                    ["cargo", "test", *args, "--tests"],
                    ["cargo", "fmt", "--check", "-p", "prism3d-storage", "-p", "production-service"],
                    ["cargo", "clippy", *args, "-p", "production-service", "--all-targets", "--", "-D", "warnings"],
                ],
            )
            self.assertCountEqual(
                build.call_args.args[1],
                [
                    ("prism3d-storage", ("lib",), "prism3d-storage"),
                    *(("prism3d-storage", ("test",), name) for name in ("admin", "filesystem", "registry", "writes")),
                ],
            )
            self.assertEqual(maps.call_args.args[1:], (["storage-binary"], root.resolve() / "storage"))

    def test_maps_include_normal_service_binaries_spawned_by_integration_tests(self) -> None:
        artifacts = [
            artifact("filament", "lib", "filament"),
            artifact("filament-service", "lib", "filament-service"),
            artifact("filament-service", "test", "health"),
            artifact("filament-service", "test", "printers"),
            artifact("filament-service", "bin", "filament-service-program", test=False),
            {"reason": "build-finished", "success": True},
        ]
        expected = plan(self.packages)["filament"]
        with patch("tools.ci.rust_owners.output", return_value=json_lines(artifacts)):
            self.assertCountEqual(
                build_tests(["cargo", "test"], expected, {}),
                [
                    "filament/filament",
                    "filament-service/filament-service",
                    "filament-service/health",
                    "filament-service/printers",
                    "filament-service/filament-service-program",
                ],
            )

    def test_local_run_uses_both_engines_without_coverage_tools(self) -> None:
        with (
            patch("tools.ci.rust_owners.workspace_packages", return_value=self.packages),
            patch("tools.ci.rust_owners.output") as output,
            patch("tools.ci.rust_owners.run_test", return_value=0) as command,
        ):
            self.assertEqual(main(["run", "printers"]), 0)
            output.assert_not_called()
            calls = command.call_args_list
            self.assertEqual([call.kwargs["env"]["MACHINES_TEST_ENGINE"] for call in calls], ["postgres", "sqlite"])
            for call in calls:
                self.assertEqual(call.args[0], ["cargo", "test", "--locked", "-p", "printer-service", "--tests"])
                self.assertEqual(call.kwargs["env"]["PRISM3D_TEST_POSTGRES"], "owned")
            self.server.assert_called_once()

    def test_only_the_fixture_harness_uses_unwrapped_cargo(self) -> None:
        with (
            patch("tools.ci.rust_owners.run_test", return_value=0) as command,
            patch("tools.ci.rust_fixtures.output", return_value=""),
        ):
            self.assertEqual(main(["run", "shared"]), 0)
            self.assertNotIn("PRISM3D_TEST_POSTGRES", command.call_args.kwargs["env"])
            self.assertIn("PRISM3D_TEST_POSTGRES_LABEL", command.call_args.kwargs["env"])
            self.assertIn("PRISM3D_TEST_RUSTFS_LABEL", command.call_args.kwargs["env"])
            self.assertNotIn("PRISM3D_TEST_RUSTFS", command.call_args.kwargs["env"])
            self.server.assert_not_called()
            self.storage.assert_not_called()

    def test_storage_registry_gets_both_servers(self) -> None:
        with patch("tools.ci.rust_owners.run_test", return_value=0) as command:
            self.assertEqual(main(["run", "storage"]), 0)
            env = command.call_args.kwargs["env"]
            self.assertEqual(env["PRISM3D_TEST_RUSTFS"], "bucket-host")
            self.assertEqual(env["PRISM3D_TEST_POSTGRES"], "owned")

    def test_ported_owners_run_the_same_targets_on_both_engines_before_export(self) -> None:
        for owner, setting in (
            ("printers", "MACHINES_TEST_ENGINE"),
            ("prism3d", "MACHINES_TEST_ENGINE"),
            ("filament", "FILAMENT_TEST_ENGINE"),
            ("host", "HOST_TEST_ENGINE"),
            ("projects", "PROJECTS_TEST_ENGINE"),
            ("production", "PRODUCTION_TEST_ENGINE"),
            ("filament-machines", "FILAMENT_TEST_ENGINE"),
            ("projects-production", "PROJECTS_TEST_ENGINE"),
        ):
            with self.subTest(owner=owner):
                self.check_engines(owner, setting)

    def check_engines(self, owner: str, setting: str) -> None:
        with (
            tempfile.TemporaryDirectory() as tmp,
            patch("tools.ci.rust_owners.workspace_packages", return_value=self.packages),
            patch("tools.ci.rust_owners.output", side_effect=["", "/toolchain/lib"]),
            patch("tools.ci.rust_owners.run_test", return_value=0) as command,
            patch("tools.ci.rust_owners.build_tests", return_value=[f"{owner}-binary"]) as build,
            patch("tools.ci.rust_owners.export_maps") as maps,
        ):
            root = Path(tmp)
            test_owner(owner, root)
            calls = command.call_args_list
            self.assertEqual([call.args[0] for call in calls], [build.call_args.args[0]] * 2)
            self.assertEqual([call.kwargs["env"][setting] for call in calls], ["postgres", "sqlite"])
            self.assertEqual([call.kwargs["env"]["PRISM3D_TEST_POSTGRES"] for call in calls], ["owned", "owned"])
            self.assertNotIn("PRISM3D_TEST_POSTGRES", build.call_args.args[2])
            self.assertNotIn("PRISM3D_TEST_RUSTFS", build.call_args.args[2])
            needs_buckets = owner in {"projects", "projects-production"}
            self.assertEqual(
                [call.kwargs["env"].get("PRISM3D_TEST_RUSTFS") for call in calls],
                ["bucket-host" if needs_buckets else None] * 2,
            )
            self.assertEqual(self.storage.call_count, int(needs_buckets))
            self.storage.reset_mock()
            self.assertEqual(maps.call_count, 1)
            if owner == "filament-machines":
                self.assertEqual(
                    calls[0].args[0], ["cargo", "test", "--locked", "-p", "filament-service", "--test", "printers"]
                )
            if owner == "projects-production":
                self.assertEqual(
                    calls[0].args[0], ["cargo", "test", "--locked", "-p", "project-service", "--test", "library"]
                )


def json_lines(messages: list[dict[str, Any]]) -> bytes:
    return "\n".join(map(json.dumps, messages)).encode()


def write_inputs(root: Path, owner: str) -> None:
    directory = root / owner
    directory.mkdir()
    (directory / "0.map").write_text(owner)
    (directory / "1.profraw").write_text(owner)


class Coverage(unittest.TestCase):
    def test_failed_conversion_fails_the_owner_even_if_other_maps_succeed(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            directory = Path(tmp)
            converter = directory / "llvm-cov"
            converter.write_text('#!/bin/sh\n[ "$2" != broken ] || exit 1\nprintf "%s" "$2" > "$4"\n')
            converter.chmod(0o755)
            with self.assertRaises(ToolError):
                export_maps(converter, ["first", "broken", "last"], directory)
            self.assertEqual((directory / "0.map").read_text(), "first")

    def test_no_partial_report_if_a_selected_owners_coverage_input_is_absent_or_empty(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_inputs(root, "host")
            write_inputs(root, "storage")
            for item in ["0.map", "1.profraw"]:
                path = root / "storage" / item
                path.write_bytes(b"")
                with self.assertRaises(MissingInputError) as raised:
                    coverage_inputs(root, ["host", "storage"])
                self.assertEqual((raised.exception.owner, raised.exception.extension), ("storage", path.suffix[1:]))
                path.write_bytes(b"data")

    def test_report_requires_every_selected_owner_artifact(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, patch("tools.ci.rust_owners.run") as run:
            root = Path(tmp)
            write_inputs(root, "host")
            with self.assertRaises(ArtifactSetMismatchError) as raised:
                report(root, ["host", "shared"])
            self.assertEqual((raised.exception.missing, raised.exception.unexpected), ({"shared"}, set()))
            run.assert_not_called()

    def test_a_missing_combined_or_peer_input_fails_even_when_the_owner_has_coverage(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, patch("tools.ci.rust_owners.run") as run:
            root = Path(tmp)
            write_inputs(root, "printers")
            with self.assertRaises(ArtifactSetMismatchError) as raised:
                report(root, ["printers", "prism3d", "filament-machines"])
            self.assertEqual(raised.exception.missing, {"prism3d", "filament-machines"})
            run.assert_not_called()

    def test_report_rejects_an_extra_complete_owner_artifact_before_running_llvm(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, patch("tools.ci.rust_owners.run") as run:
            root = Path(tmp)
            write_inputs(root, "storage")
            write_inputs(root, "host")
            with self.assertRaises(ArtifactSetMismatchError) as raised:
                report(root, ["storage"])
            self.assertEqual((raised.exception.missing, raised.exception.unexpected), (set(), {"host"}))
            run.assert_not_called()

    def test_report_feeds_llvm_the_exact_owners_maps_and_namespaced_profiles(self) -> None:
        with tempfile.TemporaryDirectory() as tmp, patch("tools.ci.rust_owners.run") as run:
            root = Path(tmp).resolve()
            for owner in ["storage", "shared"]:
                write_inputs(root, owner)

            def collect(command: list[str], *, env: dict[str, str]) -> None:
                maps = [Path(value) for flag, value in pairwise(command) if flag == "--object"]
                self.assertEqual([path.read_text() for path in maps], ["storage", "shared"])
                directory = Path(env["CARGO_LLVM_COV_TARGET_DIR"])
                self.assertEqual(
                    {path.name: path.read_text() for path in directory.iterdir()},
                    {"storage-1.profraw": "storage", "shared-1.profraw": "shared"},
                )
                self.assertEqual(command[command.index("--output-path") + 1], "lcov.info")

            run.side_effect = collect
            report(root, ["storage", "shared"])
            run.assert_called_once()
            self.assertCountEqual([path.name for path in root.iterdir()], ["storage", "shared"])

    def test_report_requires_a_nonempty_set_of_distinct_known_owners(self) -> None:
        for owners in [[], ["printers", "printers"], ["something-else"]]:
            with self.subTest(owners=owners), self.assertRaises(PlanError):
                coverage_inputs(Path(), owners)
