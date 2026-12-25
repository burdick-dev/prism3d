"""Run #790 on disposable job servers only; SQL, identity and isolation checks are Rust tests."""

import json
import os
import re
import resource
import statistics
import subprocess
import sys
import time
from collections import defaultdict
from collections.abc import Iterator, Sequence
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci import rust_owners as owners
from tools.ci.coverage.web_lcov import parse_lcov
from tools.ci.rust_postgres import job_postgres
from tools.ci.rust_results import harness
from tools.process import ToolError, output, run

ROOT = Path("target/evidence")
LANES = {
    "printers": ("filament-service", "FILAMENT_TEST_ENGINE"),
    "host_identity": ("prism3d-host", "HOST_TEST_ENGINE"),
}
POINT = re.compile(r"p790 (\w+) (\d+)$")


def record(directory: Path, **values: object) -> None:
    with (directory / "metrics.jsonl").open("a") as file:
        print(json.dumps(values), file=file)
    print(directory.name, values, flush=True)


def metrics(log: str) -> dict[str, list[int]]:
    result: dict[str, list[int]] = defaultdict(list)
    for line in log.splitlines():
        if match := POINT.search(line):
            result[match[1]].append(int(match[2]))
    return dict(result)


@contextmanager
def observe(binary: str, env: dict[str, str], directory: Path) -> Iterator[None]:
    with subprocess.Popen(
        [binary, "--nocapture"],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        env=env,
    ) as process:
        assert process.stdout
        before = []
        for line in process.stdout:
            if line.rstrip().endswith("p790 ready"):
                break
            before.append(line)
        else:
            raise ToolError("observer failed before readiness")
        record(directory, setup=metrics("".join(before)))
        try:
            yield
        finally:
            after = metrics(process.communicate("\n", timeout=30)[0])
            record(directory, observer=after, observer_code=process.returncode)
            if process.returncode or not after.get("samples"):
                raise ToolError("observer failed at teardown")


@dataclass(frozen=True)
class Build:
    lane: str
    env: dict[str, str]
    command: list[str]
    observer: str
    expected: list[str]


def build(lane: str, env: dict[str, str], binaries: dict[str, owners.Target | None]) -> Build:
    paths = {target[2]: path for path, target in binaries.items() if target}
    listed = output([paths[lane], "--list"], env=env)
    expected = sorted(line.removesuffix(": test") for line in listed.splitlines() if line.endswith(": test"))
    if not expected:
        raise ToolError("empty owner target")
    return Build(
        lane, env, ["cargo", "test", "--locked", "-p", LANES[lane][0], "--test", lane], paths["templates"], expected
    )


def timings(directory: Path, stderr: str, arm: str) -> None:
    points = metrics(stderr)
    (directory / "timings.json").write_text(json.dumps(points))
    for key, values in points.items():
        record(
            directory,
            event=key,
            count=len(values),
            total_us=sum(values),
            median_us=statistics.median(values),
            max_us=max(values),
        )
    if arm == "template":
        if "clone" not in points or "create" in points:
            raise ToolError("missing or mixed clone instrumentation")
    elif "clone" in points:
        raise ToolError("unexpected template use")


def result(directory: Path, build: Build, code: int, stdout: str, stderr: str, arm: str) -> bool:
    cases = sorted(harness(iter(stdout.splitlines())))
    (directory / "cases.json").write_text(json.dumps(cases))
    failed = [name for name, kind in cases if kind != "successful"]
    matched = [name for name, _ in cases] == build.expected
    record(directory, cases=len(cases), failed=failed, matched=matched)
    timings(directory, stderr, arm)
    return not code and not failed and matched


def execute(directory: Path, build: Build, arm: str, profiles: Path) -> bool:
    setting = LANES[build.lane][1]
    start = time.monotonic()
    with job_postgres(dict(build.env, P790_LANE=build.lane)) as job:
        setup = {"P790_PREPARE": "1"} if arm == "template" else {}
        child = {"P790_CLONE": "1"} if arm == "template" else {}
        child[setting] = "sqlite" if arm == "sqlite" else "postgres"
        child["LLVM_PROFILE_FILE"] = str(profiles / "%p-%m.profraw")
        with observe(build.observer, job | setup, directory):
            command = build.command
            if sys.platform == "linux":
                command = ["/usr/bin/time", "-f", "p790 rss_kib %M", *command]
            usage = resource.getrusage(resource.RUSAGE_CHILDREN)
            begin = time.monotonic()
            completed = run(command, env=job | child, capture=True, check=False)
            wall = time.monotonic() - begin
            end = resource.getrusage(resource.RUSAGE_CHILDREN)
            record(
                directory,
                status=completed.returncode,
                wall=wall,
                user=end.ru_utime - usage.ru_utime,
                system=end.ru_stime - usage.ru_stime,
            )
    record(directory, lifecycle=time.monotonic() - start)
    return result(directory, build, completed.returncode, completed.stdout, completed.stderr, arm)


def sample(build: Build, arm: str, number: int, maps: Path) -> bool:
    directory = ROOT / f"{number}-{arm}"
    directory.mkdir()
    with TemporaryDirectory(dir=maps.parent) as temp:
        root = Path(temp).resolve()
        passed = execute(directory, build, arm, root)
        start = time.monotonic()
        owners.merge_profiles(root, sorted(maps.glob("*.map")), sorted(root.glob("*.profraw")))
        report = Path("lcov.info").rename(directory / "lcov.info")
        lines = [hits for row in parse_lcov(report.read_text()) for _, hits in row.lines]
        record(directory, report=time.monotonic() - start, lines=len(lines), hit=sum(count > 0 for count in lines))
        return passed and bool(lines)


def experiment(lane: str, temp: Path, smoke: bool) -> bool:
    packages = owners.workspace_packages()
    targets = [
        target
        for group in owners.plan(packages).values()
        for target in group
        if target[2] in {lane, "templates"} and target[1] == ("test",)
    ]
    targets = list(dict.fromkeys(targets))
    package = LANES[lane][0]
    command = ["cargo", "test", "--locked", "-p", package, "--test", lane]
    print(command, flush=True)
    start = time.monotonic()
    selected = [target for target in targets if target[2] == lane]
    with owners.instrumented_tests(command, selected, temp / "unmeasured") as (env, binaries):
        observer = owners.build_tests(
            ["cargo", "test", "--locked", "-p", "test-support", "--test", "templates"],
            [target for target in targets if target[2] == "templates"],
            env,
        )
        record(ROOT, build=time.monotonic() - start, lane=lane)
        plan = build(lane, env, binaries | observer)
        maps = temp / "maps"
        maps.mkdir()
        cov = Path(output(["rustc", "--print", "target-libdir"]).strip()).parent / "bin/llvm-cov"
        owners.export_maps(cov, list(binaries), maps)
        order = ("fresh", "template", "sqlite") if smoke else ("fresh", "template", "template", "fresh", "sqlite")
        return all(sample(plan, arm, number, maps) for number, arm in enumerate(order))


def main(argv: Sequence[str]) -> int:
    lane, *options = argv
    smoke = options == ["smoke"]
    if not smoke and os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        raise ToolError("only disposable hosted runners can collect measurements")
    if any(key.startswith("P790_") for key in os.environ):
        raise ToolError("unexpected benchmark environment")
    ROOT.mkdir(parents=True, exist_ok=True)
    try:
        with TemporaryDirectory(dir="target") as temp:
            return 0 if experiment(lane, Path(temp).resolve(), smoke) else 1
    except (OSError, ValueError, ToolError) as error:
        print(type(error).__name__, str(error).splitlines()[0][:160], file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
