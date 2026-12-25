"""Start and remove one loopback-only PostgreSQL container for a Rust test job."""

import hashlib
import os
import secrets
import shutil
import sys
import tempfile
import time
from collections.abc import Iterator, Mapping, Sequence
from contextlib import contextmanager
from pathlib import Path

from tools.ci.rust_fixtures import POSTGRES, loopback_port, owned_container, start_server, test_environment
from tools.process import ToolError, run, run_test

STARTUP_SECONDS = 45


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
    return loopback_port(container, 5432)


def postgres_image(cluster: str) -> list[str]:
    return [
        # Cacheable owner tests must not silently change servers when the tag moves.
        "postgres:17-alpine@sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325",
        "-c",
        f"cluster_name={cluster}",
        # Parallel Filament fixtures alone saturate the default 100 slots with their
        # independent Host, Machines and Filament pools, listeners and worker connections.
        "-c",
        "max_connections=256",
    ]


@contextmanager
def job_postgres(env: Mapping[str, str]) -> Iterator[dict[str, str]]:
    """Keep the job, not any individual test process or engine pass, responsible for teardown."""
    child = test_environment(env)
    password = secrets.token_hex(16)
    cluster = "prism3d_" + hashlib.sha256(password.encode()).hexdigest()[:32]
    started = time.monotonic()
    with owned_container("postgres") as nonce:
        container = start_server("postgres", nonce, 5432, {"POSTGRES_PASSWORD": password}, postgres_image(cluster))
        port = ready_port(container, password, cluster)
        # Derive the same single leaf in Rust. Never accept an arbitrary queue path.
        root = tempfile.gettempdir()
        queue = Path(root) / f"{cluster}-{port}"
        queue.mkdir(mode=0o700)
        try:
            print(f"Started 1 disposable PostgreSQL server in {time.monotonic() - started:.2f}s", flush=True)
            yield {**child, "TMPDIR": root, POSTGRES: f"{port}:{password}"}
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
