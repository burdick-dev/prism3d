"""Start and remove labeled Docker containers for disposable Rust test jobs."""

import http.client
import os
import secrets
import signal
import sys
import time
from collections.abc import Iterator, Mapping, Sequence
from contextlib import contextmanager
from types import FrameType

from tools.process import ROOT, ToolError, output, run_test

POSTGRES = "PRISM3D_TEST_POSTGRES"
RUSTFS = "PRISM3D_TEST_RUSTFS"
IMAGE = ROOT / "crates/test-support/rustfs-image.txt"
INTERRUPTS = (signal.SIGINT, signal.SIGHUP, signal.SIGTERM)
STARTUP_SECONDS = 45


def test_environment(env: Mapping[str, str]) -> dict[str, str]:
    """Never pass application endpoints, credential overrides or a previous job to Cargo."""
    for key in (POSTGRES, RUSTFS, f"{POSTGRES}_LABEL", f"{RUSTFS}_LABEL"):
        if key in env:
            raise ToolError(f"unset {key}; the Rust test job owns its disposable server")
    return {
        key: value
        for key, value in env.items()
        if not key.endswith("DATABASE_URL") and not key.startswith(("PG", "PROJECT_S3_", "RUSTFS_", "AWS_"))
    }


def cancel(number: int, _frame: FrameType | None) -> None:
    # Do not interrupt cancellation of the test process group or the subsequent docker rm.
    for sig in INTERRUPTS:
        signal.signal(sig, signal.SIG_IGN)
    raise SystemExit(128 + number)


@contextmanager
def owned_container(service: str) -> Iterator[str]:
    """Remove only our container, even if create lost its response or Rust could not run Drop."""
    nonce = secrets.token_hex(16)
    previous = {number: signal.signal(number, cancel) for number in INTERRUPTS}
    try:
        yield nonce
    finally:
        try:
            for number in INTERRUPTS:
                signal.signal(number, signal.SIG_IGN)
            label = f"prism3d.test-{service}={nonce}"
            owned = output(["docker", "ps", "-aq", "--no-trunc", "--filter", f"label={label}"]).splitlines()
            if owned:
                output(["docker", "rm", "-fv", *owned])
        finally:
            for number, handler in previous.items():
                signal.signal(number, handler)


@contextmanager
def fallback_control(env: Mapping[str, str]) -> Iterator[dict[str, str]]:
    """Let Testcontainers own normal teardown; retain cleanup labels for cancellation."""
    child = test_environment(env)
    with owned_container("postgres") as postgres, owned_container("rustfs") as rustfs:
        yield {**child, f"{POSTGRES}_LABEL": postgres, f"{RUSTFS}_LABEL": rustfs}


def start_server(service: str, nonce: str, port: int, credentials: dict[str, str], image: Sequence[str]) -> str:
    command = [
        "docker",
        "create",
        "--label",
        f"prism3d.test-{service}={nonce}",
        "--publish",
        f"127.0.0.1::{port}",
        *(arg for key in credentials for arg in ("--env", key)),
        *image,
    ]
    container = output(command, env={**os.environ, **credentials}).strip()
    output(["docker", "start", container])
    return container


def loopback_port(container: str, internal: int) -> int:
    address = output(["docker", "port", container, f"{internal}/tcp"]).strip()
    host, _, port = address.partition(":")
    if host != "127.0.0.1" or not port.isdecimal() or not 0 < int(port) <= 65535:
        raise ToolError("expected one loopback fixture port")
    return int(port)


def ready_rustfs(port: int) -> None:
    """Probe only the published loopback socket, without proxies or redirects."""
    deadline = time.monotonic() + STARTUP_SECONDS
    while (remaining := deadline - time.monotonic()) > 0:
        connection = http.client.HTTPConnection("127.0.0.1", port, timeout=min(remaining, 2))
        try:
            connection.request("GET", "/health/ready")
            if connection.getresponse().status == 200:
                return
        except (OSError, http.client.HTTPException):
            pass  # Docker can publish the port before the listener starts.
        finally:
            connection.close()
        time.sleep(0.2)
    raise ToolError("timed out starting disposable RustFS")


@contextmanager
def job_rustfs(env: Mapping[str, str]) -> Iterator[dict[str, str]]:
    """Hand test processes a Docker identity, never an arbitrary storage endpoint."""
    child = test_environment(env)
    started = time.monotonic()
    with owned_container("rustfs") as nonce:
        credentials = {"RUSTFS_ACCESS_KEY": secrets.token_hex(16), "RUSTFS_SECRET_KEY": secrets.token_hex(16)}
        container = start_server("rustfs", nonce, 9000, credentials, [IMAGE.read_text().strip()])
        ready_rustfs(loopback_port(container, 9000))
        elapsed = time.monotonic() - started
        print(f"Started 1 disposable RustFS server in {elapsed:.2f}s (container {container[:12]})", flush=True)
        yield {**child, RUSTFS: f"{container}:{nonce}"}


def main(argv: Sequence[str]) -> int:
    """Wrap a storage-only test without starting PostgreSQL."""
    if not argv:
        print("expected a Rust test command", file=sys.stderr)
        return 2
    try:
        with job_rustfs(os.environ) as env:
            return run_test(argv, env)
    except (ToolError, OSError) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
