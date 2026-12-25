"""Supervise container-starting test processes on a dedicated disposable Actions VM."""

import json
import os
import signal
import subprocess
import time
from collections import Counter
from collections.abc import Iterable
from concurrent.futures import Future, ThreadPoolExecutor
from contextlib import ExitStack
from dataclasses import dataclass, field, replace
from datetime import datetime
from pathlib import Path
from tempfile import TemporaryFile

from tools.ci.rust_fixtures import fallback_control, job_rustfs
from tools.ci.rust_postgres import job_postgres
from tools.process import ToolError, output

# Even a process per test should fit; stop before an unbounded leak or Docker storm.
MAX_STARTS = 950
MAX_LIVE = 16
MAX_SECONDS = 1200
MIN_FREE = 2 * 1024**3


@dataclass
class Containers:
    starts: Counter[str] = field(default_factory=Counter)
    live: set[str] = field(default_factory=set)
    pending: set[str] = field(default_factory=set)
    peak: int = 0

    def record(self, event: str, container: str, image: str) -> None:
        if event == "start":
            self.live.add(container)
            self.pending.add(container)
            self.peak = max(self.peak, len(self.live))
            self.starts[image] += 1
        elif event == "die":
            self.live.discard(container)
        elif event == "destroy":
            self.pending.discard(container)
        if self.starts.total() > MAX_STARTS or self.peak > MAX_LIVE:
            raise ToolError("container budget exceeded")

    def valid(self, shared: bool, rustfs: bool, control: bool) -> bool:
        required = {"postgres", "rustfs"} if rustfs else {"postgres"}
        if self.live or self.pending or set(self.starts) != required:
            return False
        return not (shared or control) or all(count == 1 for count in self.starts.values())


def ready_seconds(container: str, start_ns: int) -> float | None:
    """Use Docker timestamps for final PostgreSQL readiness, not the temporary init server."""
    command = ["timeout", "30s", "docker", "logs", "--timestamps", "--follow", container]
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT) as logs:
        assert logs.stdout is not None
        try:
            ready = 0
            for line in logs.stdout:
                if b"database system is ready to accept connections" in line:
                    ready += 1
                    if ready == 2:
                        timestamp = datetime.fromisoformat(line.split()[0].decode())
                        return timestamp.timestamp() - start_ns / 1e9
        finally:
            logs.terminate()
    return None


def observe(stream: Iterable[str], counts: Containers, pool: ThreadPoolExecutor) -> list[Future[float | None]]:
    timings = []
    for line in stream:
        event = json.loads(line)
        actor = event["Actor"]
        attributes = actor["Attributes"]
        image = "unknown"
        if "prism3d.test-postgres" in attributes:
            image = "postgres"
        elif "prism3d.test-rustfs" in attributes:
            image = "rustfs"
        counts.record(event["Action"], actor["ID"], image)
        if event["Action"] == "start" and image == "postgres":
            timings.append(pool.submit(ready_seconds, actor["ID"], event["timeNano"]))
    return timings


def memory_mib() -> int:
    """Host memory in use including Docker, not the sum of overlapping process RSS."""
    mem = {row.split(":")[0]: int(row.split()[1]) for row in Path("/proc/meminfo").read_text().splitlines()}
    return (mem["MemTotal"] - mem["MemAvailable"]) // 1024


@dataclass(frozen=True)
class Sample:
    code: int
    seconds: float
    peak_mib: int
    starts: Counter[str]
    peak_containers: int
    ready: list[float]
    setup: float = 0
    teardown: float = 0
    cpu_wait: float = 0
    io_wait: float = 0
    valid_lifecycle: bool = False


def supervise(process: subprocess.Popen[bytes], monitor: Future[list[Future[float | None]]], start: float) -> int:
    peak = memory_mib()
    try:
        while process.poll() is None:
            if monitor.done():
                monitor.result()
                raise ToolError("lost Docker event stream")
            if time.monotonic() - start > MAX_SECONDS:
                raise ToolError("execution timeout")
            disk = os.statvfs(".")
            if disk.f_bavail * disk.f_frsize < MIN_FREE:
                raise ToolError("low disk space")
            peak = max(peak, memory_mib())
            try:
                process.wait(timeout=0.25)
            except subprocess.TimeoutExpired:
                continue
    finally:
        if process.poll() is None:
            os.killpg(process.pid, signal.SIGKILL)
    return peak


def pressure(kind: str) -> float:
    """Wall seconds with at least one task stalled on this resource, host-wide."""
    line = Path(f"/proc/pressure/{kind}").read_text().splitlines()[0]
    return int(line.split("total=")[1]) / 1e6


def check_idle(target: Path) -> None:
    if output(["docker", "ps", "-aq"]).strip():
        raise ToolError("nonempty Docker host")
    for exe in Path("/proc").glob("[0-9]*/exe"):
        try:
            path = exe.readlink()
        except (FileNotFoundError, PermissionError, ProcessLookupError):
            continue
        if path.is_relative_to(target):
            raise ToolError("orphaned test or service process")


def run_sample(
    command: list[str], env: dict[str, str], shared: bool, rustfs: bool, monitor: Future[list[Future[float | None]]]
) -> tuple[Sample, str]:
    start = time.monotonic()
    with TemporaryFile() as log, ExitStack() as stack:
        job = stack.enter_context(job_postgres(env) if shared else fallback_control(env))
        if shared and rustfs:
            job.update(stack.enter_context(job_rustfs({})))
        cpu, io = pressure("cpu"), pressure("io")
        launched = time.monotonic()
        with subprocess.Popen(
            command, env=job, stdout=log, stderr=subprocess.STDOUT, start_new_session=True
        ) as process:
            peak = supervise(process, monitor, launched)
            finished = time.monotonic()
        cpu, io = pressure("cpu") - cpu, pressure("io") - io
        stack.close()
        teardown = time.monotonic() - finished
        log.seek(0)
        text = log.read().decode(errors="replace")
    return Sample(
        process.returncode, finished - launched, peak, Counter(), 0, [], launched - start, teardown, cpu, io
    ), text


def measure(command: list[str], env: dict[str, str], lane: str, shared: bool) -> tuple[Sample, str]:
    """These streams must run concurrently so the watchdog can kill the entire test process group."""
    counts = Containers()
    rustfs = lane in {"projects-production", "shared"}
    target = Path(env["CARGO_TARGET_DIR"])
    check_idle(target)
    start = time.monotonic()
    since = f"{time.time():.9f}"
    watch = ["docker", "events", "--since", since, "--filter", "type=container", "--format", "{{json .}}"]
    with (
        ThreadPoolExecutor(max_workers=9) as pool,
        subprocess.Popen(watch, stdout=subprocess.PIPE, text=True) as events,
    ):
        assert events.stdout is not None
        monitor = pool.submit(observe, events.stdout, counts, pool)
        try:
            sample, text = run_sample(command, env, shared, rustfs, monitor)
            check_idle(target)
            if monitor.done():
                monitor.result()
                raise ToolError("lost Docker event stream")
        except ToolError:
            print("Incomplete sample:", time.monotonic() - start, "seconds,", counts.starts, "peak:", counts.peak)
            raise
        finally:
            events.terminate()
        ready = [value for future in monitor.result() if (value := future.result()) is not None]
    valid = counts.valid(shared, rustfs, lane == "shared")
    return replace(sample, starts=counts.starts, peak_containers=counts.peak, ready=ready, valid_lifecycle=valid), text
