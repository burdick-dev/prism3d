"""Start and remove one loopback-only PostgreSQL container for a Rust test job."""

import hashlib
import os
import secrets
import shutil
import signal
import sys
import tempfile
import time
from collections.abc import Iterator, Mapping, Sequence
from contextlib import contextmanager
from pathlib import Path
from types import FrameType

from tools.process import ToolError, output, run, run_test

SETTING = "PRISM3D_TEST_POSTGRES"
FALLBACK_LABEL = "PRISM3D_TEST_POSTGRES_LABEL"
STARTUP_SECONDS = 45
INTERRUPTS = (signal.SIGINT, signal.SIGHUP, signal.SIGTERM)


def test_environment(env: Mapping[str, str]) -> dict[str, str]:
    """Never pass application endpoints, libpq overrides or a previous job to Cargo."""
    for key in (SETTING, FALLBACK_LABEL):
        if key in env:
            raise ToolError(f"unset {key}; the Rust test job owns its disposable server")
    return {key: value for key, value in env.items() if not key.endswith("DATABASE_URL") and not key.startswith("PG")}


def ready_port(container: str, password: str, cluster: str) -> int:
    """The image starts a temporary Unix-socket server first. Require authenticated TCP."""
    deadline = time.monotonic() + STARTUP_SECONDS
    command = [
        "docker",
        "exec",
        "--env",
        "PGPASSWORD",
        container,
        "psql",
        "-XAt",
        "-h",
        "127.0.0.1",
        "-U",
        "postgres",
        "-c",
        "show cluster_name",
    ]
    while time.monotonic() < deadline:
        result = run(command, env=dict(os.environ, PGPASSWORD=password), capture=True, check=False)
        if result.returncode == 0:
            if result.stdout.strip() != cluster:
                raise ToolError("unexpected PostgreSQL fixture identity")
            break
        time.sleep(0.2)
    else:
        raise ToolError("timed out starting disposable PostgreSQL")
    address = output(["docker", "port", container, "5432/tcp"]).strip()
    host, _, port = address.partition(":")
    if host != "127.0.0.1" or not port.isdecimal() or not 0 < int(port) <= 65535:
        raise ToolError("expected one loopback PostgreSQL port")
    return int(port)


def cancel(number: int, _frame: FrameType | None) -> None:
    # Do not interrupt cancellation of the test process group or the subsequent docker rm.
    for sig in INTERRUPTS:
        signal.signal(sig, signal.SIG_IGN)
    raise SystemExit(128 + number)


@contextmanager
def owned_container() -> Iterator[str]:
    """Remove only our container, even if create lost its response or Rust could not run Drop."""
    nonce = secrets.token_hex(16)
    previous = {number: signal.signal(number, cancel) for number in INTERRUPTS}
    try:
        yield nonce
    finally:
        try:
            for number in INTERRUPTS:
                signal.signal(number, signal.SIG_IGN)
            label = f"prism3d.test-postgres={nonce}"
            owned = output(["docker", "ps", "-aq", "--no-trunc", "--filter", f"label={label}"]).splitlines()
            if owned:
                output(["docker", "rm", "-fv", *owned])
        finally:
            for number, handler in previous.items():
                signal.signal(number, handler)


@contextmanager
def fallback_control(env: Mapping[str, str]) -> Iterator[dict[str, str]]:
    """Let Testcontainers own normal teardown; retain a cleanup label for cancellation."""
    child = test_environment(env)
    with owned_container() as nonce:
        yield {**child, FALLBACK_LABEL: nonce}


def start_server(password: str, cluster: str, nonce: str) -> str:
    command = [
        "docker",
        "create",
        "--label",
        f"prism3d.test-postgres={nonce}",
        "--publish",
        "127.0.0.1::5432",
        "--env",
        "POSTGRES_PASSWORD",
        "postgres:17-alpine",
        "-c",
        f"cluster_name={cluster}",
        # Parallel Filament fixtures alone saturate the default 100 slots with their
        # independent Host, Machines and Filament pools, listeners and worker connections.
        "-c",
        "max_connections=256",
    ]
    container = output(command, env=dict(os.environ, POSTGRES_PASSWORD=password)).strip()
    output(["docker", "start", container])
    return container


@contextmanager
def job_postgres(env: Mapping[str, str]) -> Iterator[dict[str, str]]:
    """Keep the job, not any individual test process or engine pass, responsible for teardown."""
    child = test_environment(env)
    password = secrets.token_hex(16)
    cluster = "prism3d_" + hashlib.sha256(password.encode()).hexdigest()[:32]
    started = time.monotonic()
    with owned_container() as nonce:
        container = start_server(password, cluster, nonce)
        port = ready_port(container, password, cluster)
        # Derive the same single leaf in Rust. Never accept an arbitrary queue path.
        root = tempfile.gettempdir()
        queue = Path(root) / f"{cluster}-{port}"
        queue.mkdir(mode=0o700)
        try:
            print(f"Started 1 disposable PostgreSQL server in {time.monotonic() - started:.2f}s", flush=True)
            yield {**child, "TMPDIR": root, SETTING: f"{port}:{password}"}
        finally:
            shutil.rmtree(queue)


def main(argv: Sequence[str]) -> int:
    """Wrap an existing coverage script or a local Cargo command."""
    if not argv:
        print("expected a Rust test command", file=sys.stderr)
        return 2
    try:
        with job_postgres(os.environ) as env:
            return run_test(argv, env)
    except (ToolError, OSError) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
