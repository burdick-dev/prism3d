"""Run container-backed Rust comparisons on a disposable Actions machine, not a shared Docker host."""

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
from tools.ci.rust_fixtures import IMAGE, test_environment
from tools.ci.rust_postgres import postgres_image
from tools.process import ToolError, output, run
from tools.profiling.nextest_resources import measure
from tools.profiling.nextest_results import (
    Inventory,
    cargo_results,
    command,
    diagnostics,
    inventory,
    nextest_results,
    verify_discovery,
    write_junit,
)

EVIDENCE = Path("target/evidence")
TARGET = Path("target/llvm-cov-target").resolve()
SCOPED = {
    "prism3d": ("prism3d", ("filament_release", "workshop_permissions", "workshop_schema", "workshop_records")),
    "filament": ("filament-service", ("application", "inventory")),
}


def selection(lane: str) -> tuple[list[str], list[owners.Target]]:
    packages = owners.workspace_packages()
    targets = owners.plan(packages)[lane]
    if lane not in SCOPED:
        return owners.test_scope(lane), targets
    package, names = SCOPED[lane]
    package_id = next(item["id"] for item in packages if item["name"] == package)
    selected: list[owners.Target] = [(package_id, ("test",), name) for name in names]
    if set(selected) - set(targets):
        raise ToolError("missing representative integration test")
    return ["-p", package, *(flag for name in names for flag in ("--test", name))], selected


def record(directory: Path, **values: object) -> None:
    with (directory / "metrics.jsonl").open("a") as file:
        print(json.dumps(values), file=file)
    print({key: value for key, value in values.items() if key != "ready"}, flush=True)


def setup(lane: str, owner: str, engine: str) -> dict[str, str]:
    start = time.monotonic()
    images = [postgres_image("")[0]]
    if lane in {"projects-production", "shared"}:
        images.append(IMAGE.read_text().strip())
    for image in images:
        run(["docker", "pull", "--quiet", image])
        run(["docker", "image", "inspect", "--format", "{{.Id}}", image])
    env = dict(test_environment(os.environ), CARGO_TARGET_DIR=str(TARGET), CARGO_TERM_COLOR="never")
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


def build(lane: str, env: dict[str, str], maps: Path) -> Build:
    flags, targets = selection(lane)
    test = ["cargo", "test", "--locked", *flags]
    print(shlex.join(test), flush=True)
    start = time.monotonic()
    binaries = owners.build_tests(test, targets, env)
    record(
        EVIDENCE,
        cold_build=time.monotonic() - start,
        max_child_kib=resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss,
    )
    start = time.monotonic()
    cov = Path(output(["rustc", "--print", "target-libdir"]).strip()).parent / "bin/llvm-cov"
    owners.export_maps(cov, list(binaries), maps)
    record(EVIDENCE, export_maps=time.monotonic() - start, maps=len(binaries))
    start = time.monotonic()
    plan = inventory(output(["cargo", "nextest", "list", "--locked", *flags, "--message-format", "json"], env=env))
    if plan.binaries.keys() != {Path(path).resolve() for path, target in binaries.items() if target}:
        raise ToolError("Nextest binary inventory differs from verified Cargo targets")
    verify_discovery(test, plan, env, Path.cwd())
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


def execute(build: Build, runner: str, mode: str, directory: Path, root: Path) -> bool:
    profiles = root / build.lane
    profiles.mkdir()
    env = dict(build.env, LLVM_PROFILE_FILE=str(profiles / "%p-%m.profraw"))
    cmd = command(runner, build.flags)
    print(directory, shlex.join(cmd), flush=True)
    sample, log = measure(cmd, env, build.lane, mode == "job")
    record(directory, **vars(sample), median_ready=statistics.median(sample.ready) if sample.ready else None)
    if sample.code:
        sites = diagnostics(log, set(output(["git", "ls-files", "*.rs"]).splitlines()))
        record(directory, failures=sites or [{"category": "runner-or-process"}])
    matched = report_cases(build, runner, directory, log)
    coverage(build, directory, root)
    if not sample.valid_lifecycle:
        raise ToolError("invalid Docker lifecycle")
    return sample.code == 0 and matched


def report_cases(build: Build, runner: str, directory: Path, log: str) -> bool:
    expected = build.plan.expected.copy()
    if runner == "cargo":
        actual = cargo_results(log, build.plan, Path.cwd())
        durations: dict[tuple[str, str], float] = {}
    else:
        (native,) = [path for path in Path("target").rglob("nextest/ci/junit.xml") if path.is_file()]
        try:
            actual, durations = nextest_results(native)
        finally:
            native.unlink()
        expected = {key: value for key, value in expected.items() if value != "ignored"}
    known = {key: status for key, status in actual.items() if key in build.plan.expected}
    write_junit(directory / "junit.xml", known, durations)
    record(
        directory,
        status=dict(Counter(actual.values())),
        matched=actual == expected,
        missing=sorted(expected.keys() - actual.keys()),
        extra=len(actual.keys() - expected.keys()),
        seconds_in_cases=sum(durations.values()),
    )
    return actual == expected


def compare(build: Build, engine: str) -> bool:
    runners = ["cargo", "nextest"] if engine != "sqlite" else ["nextest", "cargo"]
    order = [(mode, runner) for mode in ("fallback", "job") for runner in runners]
    passed = True
    for round_name in ("cold", "warm"):
        if round_name == "warm":
            start = time.monotonic()
            _, targets = selection(build.lane)
            owners.build_tests(["cargo", "test", "--locked", *build.flags], targets, build.env)
            record(EVIDENCE, warm_build=time.monotonic() - start)
            order.reverse()
        for mode, runner in order:
            directory = EVIDENCE / round_name / mode / runner
            directory.mkdir(parents=True)
            with TemporaryDirectory(dir=TARGET) as temp:
                if not execute(build, runner, mode, directory, Path(temp)):
                    passed = False
    return passed


def doctests(env: dict[str, str]) -> bool:
    start = time.monotonic()
    docs = run(["cargo", "test", "--locked", "--doc", "-p", "prism3d-contracts"], env=env, capture=True, check=False)
    record(
        EVIDENCE,
        separate_doctests=time.monotonic() - start,
        code=docs.returncode,
        passed=sum(line.endswith(" ... ok") for line in docs.stdout.splitlines()),
    )
    return docs.returncode == 0


def interrupted(error: Exception) -> int:
    # Compiler diagnostics and failed test output are not evidence artifacts.
    trace = error.__traceback__
    while trace and trace.tb_next:
        trace = trace.tb_next
    print("Experiment interrupted:", type(error).__name__, trace.tb_lineno if trace else None, file=sys.stderr)
    return 1


def main(argv: Sequence[str]) -> int:
    lane, engine = argv
    owner = owners.PEER_TESTS[lane][0] if lane in owners.PEER_TESTS else lane
    if os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted" or TARGET.exists():
        raise ToolError("requires a fresh GitHub-hosted runner")
    try:
        EVIDENCE.mkdir(parents=True)
        env = setup(lane, owner, engine)
        TARGET.mkdir(exist_ok=True)
        with TemporaryDirectory(dir=TARGET) as maps:
            passed = compare(build(lane, env, Path(maps)), engine)
        if lane == "shared":
            passed = doctests(env) and passed
        return 0 if passed else 1
    except (ToolError, KeyError, ValueError, OSError, ET.ParseError) as error:
        return interrupted(error)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
