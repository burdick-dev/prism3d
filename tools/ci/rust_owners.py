"""Run one Rust owner's tests or lint, and combine selected owners' coverage."""

import argparse
import json
import os
import shlex
import subprocess
import sys
import tempfile
from collections import Counter
from collections.abc import Iterator, Sequence
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack, contextmanager
from pathlib import Path
from typing import Any

from tools.ci import rwx_results
from tools.ci.rust_fixtures import fallback_control, job_rustfs, test_environment
from tools.ci.rust_postgres import job_postgres
from tools.ci.rust_results import rust_results
from tools.process import ToolError, output, run, run_test, tee

OWNER_PACKAGES = {
    "printers": ("printer-service",),
    "filament": ("filament-service", "filament"),
    "projects": ("project-service",),
    "production": ("production-service",),
    "host": ("prism3d-host", "prism3d-host-db", "prism3d-identity", "prism3d-ai", "prism3d-home-assistant"),
    "storage": ("prism3d-storage",),
    "shared": (
        "prism3d-contracts",
        "prism3d-http",
        "prism3d-observations",
        "prism3d-snapshots",
        "prism3d-home-assistant-protocol",
        "test-support",
        "observations-bench",
    ),
}
COMPOSITION = "prism3d"
LINT_PACKAGES = {**OWNER_PACKAGES, COMPOSITION: ("prism3d",)}

# These executables exercise the real peer ports. Combined Prism3D's
# bambu::usage_feed additionally checks a real Filament reader after restart.
PEER_TESTS = {
    "filament-machines": ("filament", "filament-service", "printers"),
    "projects-production": ("projects", "project-service", "library"),
}
RUST_LANES = frozenset({*LINT_PACKAGES, *PEER_TESTS})

# Registry suites are gated in the source, so a test binary can exist but run
# zero tests without this feature. It covers both SQLite and PostgreSQL.
OWNER_FEATURES = {"storage": ("prism3d-storage/registry",)}

# Run both engines through the same selected owner lane and coverage artifacts.
OWNER_ENGINE_SETTINGS = {
    "printers": "MACHINES_TEST_ENGINE",
    COMPOSITION: "MACHINES_TEST_ENGINE",
    "filament": "FILAMENT_TEST_ENGINE",
    "host": "HOST_TEST_ENGINE",
    "projects": "PROJECTS_TEST_ENGINE",
    "production": "PRODUCTION_TEST_ENGINE",
}
DATABASE_ENGINES = ("postgres", "sqlite")

# Cargo's package id, target kinds and target name identify an executable.
Target = tuple[str, tuple[str, ...], str]


class PlanError(ToolError):
    """The Rust owner run cannot use the requested workspace or coverage inputs."""


class PackageOwnershipError(PlanError):
    """An owner is missing for a workspace package, or refers to a removed package."""

    def __init__(self, unowned: set[str], absent: set[str]) -> None:
        super().__init__(f"Cargo workspace ownership differs: unowned {sorted(unowned)}, absent {sorted(absent)}")
        self.unowned, self.absent = unowned, absent


class TargetMismatchError(PlanError):
    """Cargo built different test executables than its metadata lists."""

    def __init__(self, missing: Counter[Target], unexpected: Counter[Target]) -> None:
        super().__init__(f"Cargo test targets differ: missing {dict(missing)}, unexpected {dict(unexpected)}")
        self.missing, self.unexpected = missing, unexpected


class ArtifactSetMismatchError(PlanError):
    """The artifact staging directory does not match the selected owner set."""

    def __init__(self, missing: set[str], unexpected: set[str]) -> None:
        super().__init__(f"Rust coverage artifacts differ: missing {sorted(missing)}, unexpected {sorted(unexpected)}")
        self.missing, self.unexpected = missing, unexpected


class MissingInputError(PlanError):
    """A selected owner's coverage maps or profiles are absent or empty."""

    def __init__(self, owner: str, extension: str) -> None:
        super().__init__(f"missing or empty {extension} data for {owner}")
        self.owner, self.extension = owner, extension


def workspace_packages() -> list[dict[str, Any]]:
    """Read the packages and target declarations from the actual Cargo workspace."""
    metadata = json.loads(output(["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"]))
    members = set(metadata["workspace_members"])
    return [pkg for pkg in metadata["packages"] if pkg["id"] in members]


def target_key(package_id: str, target: dict[str, Any]) -> Target:
    return package_id, tuple(target["kind"]), target["name"]


def package_owners(packages: Sequence[dict[str, Any]]) -> dict[str, str]:
    """Assign every workspace package to exactly one primary lane."""
    owners: dict[str, str] = {}
    for name, names in LINT_PACKAGES.items():
        for package_name in names:
            if package_name in owners:
                raise PlanError(f"{package_name} is assigned to both {owners[package_name]} and {name}")
            owners[package_name] = name
    actual = {package["name"] for package in packages}
    if actual != owners.keys():
        raise PackageOwnershipError(actual - owners.keys(), owners.keys() - actual)
    return owners


def plan(packages: Sequence[dict[str, Any]]) -> dict[str, list[Target]]:
    """Assign every test target once, and validate the peer targets separately."""
    owners = package_owners(packages)
    groups: dict[str, list[Target]] = {name: [] for name in LINT_PACKAGES}
    package_ids = {package["name"]: package["id"] for package in packages}
    for package in packages:
        groups[owners[package["name"]]].extend(
            target_key(package["id"], target) for target in package["targets"] if target["test"]
        )
    for lane, (owner, package_name, target) in PEER_TESTS.items():
        expected = (package_ids[package_name], ("test",), target)
        if groups[owner].count(expected) != 1:
            raise PlanError(f"{lane}: missing or duplicate Cargo target {package_name}/{target}")
        groups[lane] = [expected]
    return groups


def scope(owner: str) -> list[str]:
    """Share one explicit package and feature selection between test and lint."""
    flags = [flag for package in LINT_PACKAGES[owner] for flag in ("-p", package)]
    for feature in OWNER_FEATURES.get(owner, ()):
        flags.extend(["--features", feature])
    return flags


def test_scope(lane: str) -> list[str]:
    """A peer job selects the actual linked test executable, not the peer's owner checks."""
    if lane in PEER_TESTS:
        _, package_name, test = PEER_TESTS[lane]
        return ["-p", package_name, "--test", test]
    return [*scope(lane), "--tests"]


def verify(expected: Sequence[Target], actual: Sequence[Target]) -> None:
    """Fail on any omitted (including feature-gated), duplicate or extra executable."""
    planned, built = Counter(expected), Counter(actual)
    if planned != built:
        raise TargetMismatchError(planned - built, built - planned)


def build_tests(command: Sequence[str], expected: Sequence[Target], env: dict[str, str]) -> dict[str, Target | None]:
    """Use Cargo's artifact list, not a scan of the cache or a build-layout convention."""
    build = output([*command, "--no-run", "--message-format=json-render-diagnostics"], env=env)
    artifacts = [
        message
        for line in build.splitlines()
        if (message := json.loads(line))["reason"] == "compiler-artifact" and message.get("executable")
    ]
    tests = [message for message in artifacts if message["profile"]["test"]]
    verified = [target_key(message["package_id"], message["target"]) for message in tests]
    verify(expected, verified)
    # Integration tests can spawn non-test binaries through CARGO_BIN_EXE_*.
    binaries: dict[str, Target | None] = {message["executable"]: None for message in artifacts}
    binaries.update({message["executable"]: target for message, target in zip(tests, verified, strict=True)})
    return binaries


def run_tests(lane: str, command: list[str], env: dict[str, str], labels: dict[str, str] | None = None) -> None:
    """Use the same database passes for local and instrumented test runs."""
    # The shared fixture tests exercise the same Testcontainers fallback as plain Cargo.
    with ExitStack() as stack:
        job = stack.enter_context(fallback_control(env) if lane == "shared" else job_postgres(env))
        if lane in {"storage", "projects", "projects-production"}:
            job.update(stack.enter_context(job_rustfs({})))
        run_passes(lane, command, job, labels)


def run_passes(lane: str, command: list[str], env: dict[str, str], labels: dict[str, str] | None) -> None:
    owner = PEER_TESTS[lane][0] if lane in PEER_TESTS else lane
    setting = OWNER_ENGINE_SETTINGS.get(owner)
    for engine in DATABASE_ENGINES if setting else ("default",):
        if setting:
            print(f"Testing the {owner} owner on {engine}", flush=True)
            env = {**env, setting: engine}
        if labels is None:
            if status := run_test(command, env=env):
                raise ToolError(f"cargo exited {status}")
        else:
            report_pass(f"rust-{lane}-{engine}", command, env, labels)


def report_pass(suite: str, command: list[str], env: dict[str, str], labels: dict[str, str]) -> None:
    status, lines = tee(command, {**env, "CARGO_TERM_COLOR": "never"})
    rwx_results.report(suite, lambda: rust_results(suite, labels, lines, success=status == 0))
    if status:
        raise ToolError(f"cargo exited {status}")


def test_owner(owner: str, root: Path | None, *, captain: bool = False) -> None:
    """Run one lane, collecting coverage only when given an artifact directory."""
    packages = workspace_packages()
    targets = plan(packages)[owner]
    if not targets:
        raise PlanError(f"no Cargo test targets for {owner}")
    # --tests selects targets with test=true inside these packages, not named
    # integration tests across the workspace, and keeps Cargo's test runtime setup.
    command = ["cargo", "test", "--locked", *test_scope(owner)]
    print(shlex.join(command), flush=True)
    if root is None:
        run_tests(owner, command, test_environment(os.environ))
        return

    with instrumented_tests(command, targets, root.resolve() / owner) as (env, binaries):
        labels = None
        if captain:
            names = {package["id"]: package["name"] for package in packages}
            labels = {
                Path(path).name: f"{names[target[0]]}/{'+'.join(target[1])}:{target[2]}"
                for path, target in binaries.items()
                if target
            }
        run_tests(owner, command, env, labels)


@contextmanager
def instrumented_tests(
    command: list[str], targets: Sequence[Target], directory: Path
) -> Iterator[tuple[dict[str, str], dict[str, Target | None]]]:
    """Build and verify one Cargo scope, exporting its maps only after the caller's tests pass."""
    directory.mkdir(parents=True)
    env = test_environment(os.environ)
    env["CARGO_TARGET_DIR"] = str(Path("target/llvm-cov-target").resolve())
    settings = output(["cargo", "llvm-cov", "show-env"], env=env)
    for item in shlex.split(settings):
        key, _, value = item.partition("=")
        env[key] = value
    env["LLVM_PROFILE_FILE"] = str(directory / "%p-%m.profraw")

    binaries = build_tests(command, targets, env)
    yield env, binaries
    libdir = output(["rustc", "--print", "target-libdir"]).strip()
    cov = Path(libdir).parent / "bin/llvm-cov"
    export_maps(cov, list(binaries), directory)


def lint_owners(owners: Sequence[str]) -> None:
    """Check all selected packages together without rebuilding their common dependencies."""
    package_owners(workspace_packages())
    packages = [flag for owner in owners for package in LINT_PACKAGES[owner] for flag in ("-p", package)]
    run(["cargo", "fmt", "--check", *packages])
    flags = [flag for owner in owners for flag in scope(owner)]
    run(["cargo", "clippy", "--locked", *flags, "--all-targets", "--", "-D", "warnings"])


def export_maps(cov: Path, binaries: Sequence[str], directory: Path) -> None:
    """LLVM accepts one binary per conversion. Limit how many large binaries it reads at once."""

    def convert(item: tuple[int, str]) -> None:
        index, binary = item
        run([cov, "convert-for-testing", binary, "-o", directory / f"{index}.map"])

    with ThreadPoolExecutor(max_workers=4) as workers:
        # Consume the results so a failed conversion fails the owner.
        list(workers.map(convert, enumerate(binaries)))


def coverage_inputs(root: Path, owners: Sequence[str]) -> tuple[list[Path], list[Path]]:
    """Require exactly one artifact directory per selected owner before inspecting any inputs."""
    selected = set(owners)
    if not selected or len(owners) != len(selected) or selected - RUST_LANES:
        raise PlanError(f"expected a nonempty set of known Rust owners, got {list(owners)}")
    return llvm_inputs(root, owners)


def llvm_inputs(root: Path, owners: Sequence[str]) -> tuple[list[Path], list[Path]]:
    """Validate the selected PR owner directories or the fixed Main pass directories."""
    selected = set(owners)
    found: set[str] = set()
    unexpected: set[str] = set()
    for artifact in root.iterdir():
        if artifact.name in selected and artifact.is_dir():
            found.add(artifact.name)
        else:
            unexpected.add(artifact.name)
    if found != selected or unexpected:
        raise ArtifactSetMismatchError(selected - found, unexpected)

    maps: list[Path] = []
    profiles: list[Path] = []
    for owner in owners:
        maps.extend(required_inputs(root / owner, "map"))
        profiles.extend(required_inputs(root / owner, "profraw"))
    return maps, profiles


def required_inputs(directory: Path, extension: str) -> list[Path]:
    inputs = sorted(directory.glob(f"*.{extension}"))
    if not inputs or any(not path.is_file() or path.stat().st_size == 0 for path in inputs):
        raise MissingInputError(directory.name, extension)
    return inputs


def report(root: Path, owners: Sequence[str]) -> None:
    """Merge only the selected owners' counters into lcov.info."""
    maps, profiles = coverage_inputs(root.resolve(), owners)
    merge_profiles(root, maps, profiles)


def merge_profiles(root: Path, maps: Sequence[Path], profiles: Sequence[Path]) -> None:
    """Merge counters before computing line coverage."""
    # A fresh directory excludes stale binaries, and namespacing avoids PID collisions.
    with tempfile.TemporaryDirectory(dir=root) as directory:
        for profile in profiles:
            (Path(directory) / f"{profile.parent.name}-{profile.name}").symlink_to(profile)
        command = ["cargo", "llvm-cov", "report", "--lcov", "--output-path", "lcov.info"]
        for path in maps:
            command.extend(["--object", str(path)])
        run(command, env=dict(os.environ, CARGO_LLVM_COV_TARGET_DIR=str(Path(directory).resolve())))


def main(argv: Sequence[str]) -> int:
    """Run an owner test or lint lane, or combine coverage from specified owners."""
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest="action", required=True)
    local = actions.add_parser("run", help="Run tests without collecting coverage")
    local.add_argument("owner", choices=sorted(RUST_LANES))
    local.set_defaults(directory=None)
    test = actions.add_parser("test", help="Run tests and save CI coverage inputs")
    test.add_argument("owner", choices=sorted(RUST_LANES))
    test.add_argument("directory", type=Path)
    test.add_argument("--captain", action="store_true")
    lint = actions.add_parser("lint")
    lint.add_argument("owners", choices=LINT_PACKAGES, nargs="+")
    merge = actions.add_parser("report")
    merge.add_argument("directory", type=Path)
    merge.add_argument("owners", choices=sorted(RUST_LANES), nargs="+")
    args = parser.parse_args(argv)
    try:
        if args.action == "report":
            report(args.directory, args.owners)
        elif args.action == "lint":
            lint_owners(args.owners)
        else:
            test_owner(args.owner, args.directory, captain=args.action == "test" and args.captain)
    except (ToolError, OSError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
