"""Run disjoint Cargo test targets and export one workspace coverage report."""

import argparse
import json
import os
import shlex
import subprocess
import sys
import tempfile
from collections import Counter
from collections.abc import Sequence
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

SHARDS = ("prism3d", "projects", "filament", "interfaces")

# A Cargo test target: its package id, its kind (lib, bin or test) and its name.
Target = tuple[str, str, str]


class PlanError(Exception):
    """The workspace's test targets cannot be split into shards as they are."""


class UnhandledTargetError(PlanError):
    """A test target of a kind no shard is assigned."""

    def __init__(self, kind: str, name: str) -> None:
        super().__init__(f"unhandled test target: {kind} {name}")
        self.kind, self.name = kind, name


class AmbiguousSelectorError(PlanError):
    """Two shards would both run every workspace test target with this name."""

    def __init__(self, name: str) -> None:
        super().__init__(f"ambiguous workspace test selector: {name}")
        self.name = name


class EmptyShardError(PlanError):
    """A shard with no targets would run the entire workspace."""


class TargetMismatchError(PlanError):
    """Cargo built different test executables than the plan selected."""

    def __init__(self, missing: Counter[Target], unexpected: Counter[Target]) -> None:
        super().__init__(f"Cargo test targets differ: missing {missing}, unexpected {unexpected}")
        self.missing, self.unexpected = missing, unexpected


class MissingInputError(PlanError):
    """A shard's coverage maps or profiles are absent or empty."""

    def __init__(self, shard: str, extension: str) -> None:
        super().__init__(f"missing or empty {extension} data for {shard}")
        self.shard, self.extension = shard, extension


def shard_for(package: str, kind: str, name: str) -> str:
    """Keep workspace unit tests together and balance integration targets by CI runtime."""
    if kind in ("lib", "bin"):
        return "interfaces"
    if kind != "test":
        raise UnhandledTargetError(kind, name)
    if package == "prism3d":
        return "filament" if name in ("ai_chatgpt", "ai_providers") else "prism3d"
    if package == "filament-service":
        return "interfaces" if name in ("public_api", "spoolman", "printers") else "filament"
    return "projects"


def plan(packages: Sequence[dict[str, Any]]) -> dict[str, list[Target]]:
    """Check that workspace-wide Cargo selectors don't overlap across shards."""
    groups: dict[str, list[Target]] = {name: [] for name in SHARDS}
    owners: dict[str, str] = {}
    for package in packages:
        for target in package["targets"]:
            if not target["test"]:
                continue
            (kind,) = target["kind"]
            name = target["name"]
            shard = shard_for(package["name"], kind, name)
            # --workspace --test NAME selects *all* packages with that target name.
            if kind == "test" and owners.setdefault(name, shard) != shard:
                raise AmbiguousSelectorError(name)
            groups[shard].append((package["id"], kind, name))
    return groups


def selectors(targets: Sequence[Target]) -> list[str]:
    """Turn a shard's targets into the Cargo flags that select exactly them."""
    if not targets:
        raise EmptyShardError
    flags = []
    for kind, flag in [("lib", "--lib"), ("bin", "--bins")]:
        if any(k == kind for _, k, _ in targets):
            flags.append(flag)
    for name in sorted({name for _, kind, name in targets if kind == "test"}):
        flags.extend(["--test", name])
    return flags


def verify(expected: Sequence[Target], actual: Sequence[Target]) -> None:
    """Require Cargo to have built each planned test executable exactly once, and no other."""
    planned, built = Counter(expected), Counter(actual)
    if planned != built:
        raise TargetMismatchError(planned - built, built - planned)


def run_shard(name: str, root: Path) -> None:
    """Build and run one shard's tests under coverage, and keep its maps and profiles."""
    metadata = subprocess.check_output(["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"])
    targets = plan(json.loads(metadata)["packages"])[name]
    command = ["cargo", "test", "--locked", "--workspace", *selectors(targets)]
    print(shlex.join(command), flush=True)

    # Match main's dependency cache, but never pick up profiles from a previous run.
    directory = root.resolve() / name
    directory.mkdir(parents=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(Path("target/llvm-cov-target").resolve()))
    settings = subprocess.check_output(["cargo", "llvm-cov", "show-env"], env=env, text=True)
    for item in shlex.split(settings):
        key, _, value = item.partition("=")
        env[key] = value
    env["LLVM_PROFILE_FILE"] = str(directory / "%p-%m.profraw")

    # Use Cargo's artifact list, not a scan of the cache or a build-layout convention.
    build = subprocess.check_output([*command, "--no-run", "--message-format=json-render-diagnostics"], env=env)
    executables = [m for m in map(json.loads, build.splitlines()) if m.get("executable")]
    built = [
        (m["package_id"], m["target"]["kind"][0], m["target"]["name"]) for m in executables if m["profile"]["test"]
    ]
    verify(targets, built)
    subprocess.run(command, env=env, check=True)

    # Include non-test binaries too: integration tests can spawn them through CARGO_BIN_EXE_*.
    libdir = subprocess.check_output(["rustc", "--print", "target-libdir"], text=True).strip()
    cov = Path(libdir).parent / "bin/llvm-cov"
    export_maps(cov, [artifact["executable"] for artifact in executables], directory)


def export_maps(cov: Path, binaries: Sequence[str], directory: Path) -> None:
    """LLVM accepts one binary per conversion. Limit how many large binaries it reads at once."""

    def convert(item: tuple[int, str]) -> None:
        index, binary = item
        subprocess.run([cov, "convert-for-testing", binary, "-o", directory / f"{index}.map"], check=True)

    with ThreadPoolExecutor(max_workers=4) as workers:
        # Consume the results so a failed conversion fails the shard.
        list(workers.map(convert, enumerate(binaries)))


def coverage_inputs(root: Path) -> tuple[list[Path], list[Path]]:
    """Collect every shard's maps and profiles, refusing a partial set."""
    maps: list[Path] = []
    profiles: list[Path] = []
    for name in SHARDS:
        for extension, files in [("map", maps), ("profraw", profiles)]:
            inputs = sorted((root / name).glob(f"*.{extension}"))
            if not inputs or any(path.stat().st_size == 0 for path in inputs):
                raise MissingInputError(name, extension)
            files.extend(inputs)
    return maps, profiles


def report(root: Path) -> None:
    """Merge every shard's counters into one workspace LCOV report."""
    maps, profiles = coverage_inputs(root.resolve())
    # Let the same LLVM tools as main merge counters before computing line coverage.
    # A fresh directory excludes stale binaries, and namespacing avoids PID collisions.
    with tempfile.TemporaryDirectory() as directory:
        for profile in profiles:
            (Path(directory) / f"{profile.parent.name}-{profile.name}").symlink_to(profile)
        command = ["cargo", "llvm-cov", "report", "--lcov", "--output-path", "lcov.info"]
        for path in maps:
            command.extend(["--object", str(path)])
        subprocess.run(command, env=dict(os.environ, CARGO_LLVM_COV_TARGET_DIR=directory), check=True)


def main(argv: Sequence[str]) -> int:
    """Run one shard, or `report` to combine the shards already run into lcov.info."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=[*SHARDS, "report"])
    parser.add_argument("directory", type=Path)
    args = parser.parse_args(argv)
    try:
        if args.action == "report":
            report(args.directory)
        else:
            run_shard(args.action, args.directory)
    except (PlanError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
