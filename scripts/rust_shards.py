"""Run disjoint Cargo test targets and export one workspace coverage report."""

import argparse
import json
import os
import shlex
import subprocess
import tempfile
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


SHARDS = ("prism3d", "projects", "filament", "interfaces")


def shard_for(package, kind, name):
    """Keep workspace unit tests together and balance integration targets by CI runtime."""
    if kind in ("lib", "bin"):
        return "interfaces"
    if kind != "test":
        raise ValueError(f"unhandled test target: {kind} {name}")
    if package == "prism3d":
        return "filament" if name in ("ai_chatgpt", "ai_providers") else "prism3d"
    if package == "filament-service":
        return "interfaces" if name in ("public_api", "spoolman", "printers") else "filament"
    return "projects"


def plan(packages):
    """Check that workspace-wide Cargo selectors don't overlap across shards."""
    groups = {name: [] for name in SHARDS}
    owners = {}
    for package in packages:
        for target in package["targets"]:
            if not target["test"]:
                continue
            (kind,) = target["kind"]
            name = target["name"]
            shard = shard_for(package["name"], kind, name)
            # --workspace --test NAME selects *all* packages with that target name.
            if kind == "test" and owners.setdefault(name, shard) != shard:
                raise ValueError(f"ambiguous workspace test selector: {name}")
            groups[shard].append((package["id"], kind, name))
    return groups


def selectors(targets):
    if not targets:
        raise ValueError("empty shard would run the entire workspace")
    flags = []
    for kind, flag in [("lib", "--lib"), ("bin", "--bins")]:
        if any(k == kind for _, k, _ in targets):
            flags.append(flag)
    for name in sorted({name for _, kind, name in targets if kind == "test"}):
        flags.extend(["--test", name])
    return flags


def verify(expected, actual):
    expected, actual = Counter(expected), Counter(actual)
    if expected != actual:
        raise ValueError(
            f"Cargo test targets differ: missing {expected - actual}, unexpected {actual - expected}"
        )


def run_shard(name, root):
    metadata = subprocess.check_output(["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"])
    targets = plan(json.loads(metadata)["packages"])[name]
    command = ["cargo", "test", "--locked", "--workspace", *selectors(targets)]
    print(shlex.join(command), flush=True)

    # Match main's dependency cache, but never pick up profiles from a previous run.
    directory = root.resolve() / name
    directory.mkdir(parents=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(Path("target/llvm-cov-target").resolve()))
    settings = subprocess.check_output(["cargo", "llvm-cov", "show-env"], env=env, text=True)
    env.update(item.split("=", 1) for item in shlex.split(settings))
    env["LLVM_PROFILE_FILE"] = str(directory / "%p-%m.profraw")

    # Use Cargo's artifact list, not a scan of the cache or a build-layout convention.
    build = subprocess.check_output(
        [*command, "--no-run", "--message-format=json-render-diagnostics"], env=env
    )
    executables = [m for m in map(json.loads, build.splitlines()) if m.get("executable")]
    built = [
        (m["package_id"], m["target"]["kind"][0], m["target"]["name"])
        for m in executables
        if m["profile"]["test"]
    ]
    verify(targets, built)
    subprocess.run(command, env=env, check=True)

    # Include non-test binaries too: integration tests can spawn them through CARGO_BIN_EXE_*.
    libdir = subprocess.check_output(["rustc", "--print", "target-libdir"], text=True).strip()
    cov = Path(libdir).parent / "bin/llvm-cov"
    export_maps(cov, [artifact["executable"] for artifact in executables], directory)


def export_maps(cov, binaries, directory):
    """LLVM accepts one binary per conversion. Limit how many large binaries it reads at once."""
    def convert(item):
        index, binary = item
        subprocess.run([cov, "convert-for-testing", binary, "-o", directory / f"{index}.map"], check=True)

    with ThreadPoolExecutor(max_workers=4) as workers:
        # Consume the results so a failed conversion fails the shard.
        list(workers.map(convert, enumerate(binaries)))


def coverage_inputs(root):
    maps, profiles = [], []
    for name in SHARDS:
        for extension, files in [("map", maps), ("profraw", profiles)]:
            inputs = sorted((root / name).glob(f"*.{extension}"))
            if not inputs or any(path.stat().st_size == 0 for path in inputs):
                raise ValueError(f"missing or empty {extension} data for {name}")
            files.extend(inputs)
    return maps, profiles


def report(root):
    maps, profiles = coverage_inputs(root.resolve())
    # Let the same LLVM tools as main merge counters before computing line coverage.
    # A fresh directory excludes stale binaries, and namespacing avoids PID collisions.
    with tempfile.TemporaryDirectory() as directory:
        for profile in profiles:
            (Path(directory) / f"{profile.parent.name}-{profile.name}").symlink_to(profile)
        command = ["cargo", "llvm-cov", "report", "--lcov", "--output-path", "lcov.info"]
        for path in maps:
            command.extend(["--object", path])
        subprocess.run(command, env=dict(os.environ, CARGO_LLVM_COV_TARGET_DIR=directory), check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=[*SHARDS, "report"])
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    if args.action == "report":
        report(args.directory)
    else:
        run_shard(args.action, args.directory)
