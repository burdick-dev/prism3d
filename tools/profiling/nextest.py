"""Run container-backed Rust tests twice on a disposable Actions machine, not a shared Docker host."""

import json
import os
import resource
import shlex
import statistics
import sys
import time
import xml.etree.ElementTree as ET
from collections import Counter
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci import rust_owners as owners
from tools.ci.coverage.web_lcov import parse_lcov
from tools.process import ToolError, output, run
from tools.profiling.nextest_resources import measure
from tools.profiling.nextest_results import Inventory, cargo_results, command, inventory, nextest_results, write_junit

EVIDENCE = Path("target/evidence")
TARGET = Path("target/llvm-cov-target").resolve()
RUSTFS = "rustfs/rustfs:1.0.7@sha256:69bd3c4d8d79b74723bfd68c9fbd9085155d4d4b44a5a136d87502f3075cc68c"


def record(directory: Path, **values: object) -> None:
    with (directory / "metrics.jsonl").open("a") as file:
        print(json.dumps(values), file=file)
    print({key: value for key, value in values.items() if key != "ready"}, flush=True)


def setup(lane: str, owner: str, engine: str) -> dict[str, str]:
    start = time.monotonic()
    images = ["postgres:17-alpine"]
    if lane == "projects-production":
        images.append(RUSTFS)
    for image in images:
        run(["docker", "pull", "--quiet", image])
        run(["docker", "image", "inspect", "--format", "{{.Id}}", image])
    env = dict(os.environ, CARGO_TARGET_DIR=str(TARGET), CARGO_TERM_COLOR="never")
    if owner in owners.OWNER_ENGINE_SETTINGS:
        env[owners.OWNER_ENGINE_SETTINGS[owner]] = engine
    for setting in shlex.split(output(["cargo", "llvm-cov", "show-env"], env=env)):
        key, _, value = setting.partition("=")
        env[key] = value
    record(EVIDENCE, setup=time.monotonic() - start, lane=lane, engine=engine)
    return env


@dataclass(frozen=True)
class Build:
    lane: str
    flags: list[str]
    plan: Inventory
    maps: Path
    env: dict[str, str]


def build(lane: str, flags: list[str], env: dict[str, str], maps: Path) -> Build:
    targets = owners.plan(owners.workspace_packages())[lane]
    test = ["cargo", "test", "--locked", *flags]
    print(shlex.join(test), flush=True)
    start = time.monotonic()
    # PR merge checks see the path-keyed inventory from #786; the pinned head sees a path list.
    binaries = list(owners.build_tests(test, targets, env))
    record(
        EVIDENCE,
        cold_build=time.monotonic() - start,
        max_child_kib=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
    )
    start = time.monotonic()
    cov = Path(output(["rustc", "--print", "target-libdir"]).strip()).parent / "bin/llvm-cov"
    owners.export_maps(cov, binaries, maps)
    record(EVIDENCE, export_maps=time.monotonic() - start, maps=len(binaries))
    start = time.monotonic()
    plan = inventory(output(["cargo", "nextest", "list", "--locked", *flags, "--message-format", "json"], env=env))
    if len(plan.binaries) != len(targets) or plan.binaries.keys() - {Path(path).resolve() for path in binaries}:
        raise ToolError("Nextest binary inventory differs from verified Cargo targets")
    record(EVIDENCE, list_tests=time.monotonic() - start, binaries=len(targets), discovered=len(plan.expected))
    (EVIDENCE / "plan.json").write_text(json.dumps(sorted((*key, status) for key, status in plan.expected.items())))
    return Build(lane, flags, plan, maps, env)


def coverage(build: Build, directory: Path, root: Path) -> None:
    start = time.monotonic()
    for path in build.maps.glob("*.map"):
        (root / build.lane / path.name).hardlink_to(path)
    owners.report(root, [build.lane])
    export = time.monotonic() - start
    report = Path("lcov.info").rename(directory / "lcov.info")
    records = parse_lcov(report.read_text())
    if not records:
        raise ToolError("no LCOV data")
    record(
        directory,
        export=export,
        files=len(records),
        lines=sum(len(row.lines) for row in records),
        hits=sum(count > 0 for row in records for _, count in row.lines),
        raw_profiles=len(list((root / build.lane).glob("*.profraw"))),
    )


def execute(build: Build, runner: str, directory: Path, root: Path) -> bool:
    profiles = root / build.lane
    profiles.mkdir()
    env = dict(build.env, LLVM_PROFILE_FILE=str(profiles / "%p-%m.profraw"))
    cmd = command(runner, build.flags)
    print(directory, shlex.join(cmd), flush=True)
    sample, log = measure(cmd, env)
    record(directory, **vars(sample), median_ready=statistics.median(sample.ready) if sample.ready else None)
    expected = build.plan.expected.copy()
    if runner == "cargo":
        actual = cargo_results(log, build.plan, Path.cwd())
        durations: dict[tuple[str, str], float] = {}
    else:
        (native,) = [path for path in Path("target").rglob("nextest/ci/junit.xml") if path.is_file()]
        actual, durations = nextest_results(native)
        native.unlink()
        expected = {key: value for key, value in expected.items() if value != "ignored"}
    write_junit(directory / "junit.xml", actual, durations)
    record(
        directory,
        status=dict(Counter(actual.values())),
        matched=actual == expected,
        missing=len(expected.keys() - actual.keys()),
        extra=len(actual.keys() - expected.keys()),
        seconds_in_cases=sum(durations.values()),
    )
    coverage(build, directory, root)
    return sample.code == 0 and actual == expected


def compare(build: Build, engine: str) -> bool:
    order = ["cargo", "nextest"] if engine != "sqlite" else ["nextest", "cargo"]
    for round_name in ("cold", "warm"):
        if round_name == "warm":
            start = time.monotonic()
            targets = owners.plan(owners.workspace_packages())[build.lane]
            owners.build_tests(["cargo", "test", "--locked", *build.flags], targets, build.env)
            record(EVIDENCE, warm_build=time.monotonic() - start)
            order.reverse()
        passed = True
        for runner in order:
            directory = EVIDENCE / round_name / runner
            directory.mkdir(parents=True)
            with TemporaryDirectory(dir=TARGET) as temp:
                if not execute(build, runner, directory, Path(temp)):
                    passed = False
        if not passed:
            return False
    return True


def main(argv: Sequence[str]) -> int:
    lane, engine = argv
    selection = owners.test_scope(lane)
    if isinstance(selection, tuple):
        flags, owner = selection
    else:
        flags = selection
        owner = owners.PEER_TESTS[lane][0] if lane in owners.PEER_TESTS else lane
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or TARGET.exists():
        raise ToolError("requires a fresh GitHub-hosted runner")
    try:
        EVIDENCE.mkdir(parents=True)
        env = setup(lane, owner, engine)
        TARGET.mkdir(exist_ok=True)
        with TemporaryDirectory(dir=TARGET) as maps:
            passed = compare(build(lane, flags, env, Path(maps)), engine)
        if lane == "shared":
            start = time.monotonic()
            run(["cargo", "test", "--locked", "--doc", "-p", "prism3d-contracts"], env=env)
            record(EVIDENCE, separate_doctests=time.monotonic() - start)
        return 0 if passed else 1
    except (ToolError, KeyError, ValueError, OSError, ET.ParseError) as error:
        # Compiler diagnostics and failed test output are not evidence artifacts.
        print("Experiment interrupted:", type(error).__name__, str(error).splitlines()[0][:100], file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
