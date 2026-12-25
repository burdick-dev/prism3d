"""Exercise the job lifecycle with a Docker stand-in or a real disposable local daemon."""

import hashlib
import http.client
import os
import signal
import socket
import sys
import unittest
from contextlib import redirect_stdout
from io import BytesIO, StringIO, TextIOWrapper
from pathlib import Path
from subprocess import CompletedProcess
from types import SimpleNamespace
from unittest.mock import patch

from tools.ci import rust_fixtures as fixtures
from tools.ci import rust_postgres as pg
from tools.ci.rust_fixtures import ready_rustfs
from tools.process import ToolError, output, run, tee

# The child exits on TERM. Its descendant ignores TERM and keeps both the tee pipe
# and the probe connection open until killed. A broken test cannot leave it behind.
HOLD_PIPE = """
import os, signal, socket, sys
supervisor = os.getppid()
if not os.fork():
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    signal.alarm(10)
    probe = socket.create_connection(("127.0.0.1", int(sys.argv[1])))
    probe.sendall(b"ready")
    os.kill(supervisor, signal.SIGTERM)
signal.pause()
"""


class JobEnvironment(unittest.TestCase):
    def test_cargo_never_inherits_application_endpoints_or_libpq_overrides(self) -> None:
        env = {"DATABASE_URL": "unused", "PRISM3D_HOST_DATABASE_URL": "unused", "PGHOSTADDR": "unused", "PATH": "bin"}
        self.assertEqual(fixtures.test_environment(env), {"PATH": "bin"})
        for value in ("", "postgres://localhost/app"):
            with self.assertRaises(ToolError):
                fixtures.test_environment({fixtures.POSTGRES: value})

    def test_cargo_never_inherits_storage_overrides_or_another_job(self) -> None:
        env = {"PROJECT_S3_ENDPOINT": "unused", "RUSTFS_SECRET_KEY": "unused", "AWS_ACCESS_KEY_ID": "unused"}
        self.assertEqual(fixtures.test_environment(env), {})
        for setting in ("PRISM3D_TEST_RUSTFS", "PRISM3D_TEST_RUSTFS_LABEL"):
            for value in ("", "http://localhost:9000", "stale"):
                with self.assertRaises(ToolError):
                    fixtures.test_environment({setting: value})

    def test_rustfs_waits_for_http_200_on_the_loopback_ready_route_without_following_redirects(self) -> None:
        with (
            patch.object(http.client, "HTTPConnection") as connect,
            patch("tools.ci.rust_fixtures.time.sleep"),
            patch("tools.ci.rust_fixtures.time.monotonic", side_effect=[0, 0, 1, 2, 3]),
        ):
            connection = connect.return_value
            connection.getresponse.side_effect = [
                ConnectionRefusedError(),
                SimpleNamespace(status=302),
                SimpleNamespace(status=503),
                SimpleNamespace(status=200),
            ]
            ready_rustfs(40001)
            connect.assert_called_with("127.0.0.1", 40001, timeout=2)
            connection.request.assert_called_with("GET", "/health/ready")
            self.assertEqual(connection.close.call_count, 4)

    def test_an_unready_or_unexpected_server_is_not_loaned_to_cargo(self) -> None:
        with patch.object(pg, "STARTUP_SECONDS", 0), self.assertRaises(ToolError):
            pg.ready_port("fixture", "secret", "expected")
        with patch.object(pg, "run", return_value=CompletedProcess([], 0, "other")), self.assertRaises(ToolError):
            pg.ready_port("fixture", "secret", "expected")
        with (
            patch.object(pg, "run", return_value=CompletedProcess([], 0, "expected")),
            patch.object(fixtures, "output", return_value="0.0.0.0:34567"),
            self.assertRaises(ToolError),
        ):
            pg.ready_port("fixture", "secret", "expected")


class Lifecycle(unittest.TestCase):
    """Set PRISM3D_TEST_DOCKER=1 to exercise the same cases against Docker."""

    def setUp(self) -> None:
        self.real = os.environ.get("PRISM3D_TEST_DOCKER") == "1"
        self.containers: dict[str, str] = {}
        self.enterContext(patch.object(fixtures, "output", side_effect=self.docker))
        if not self.real:
            self.enterContext(patch.object(pg, "ready_port", side_effect=[40001, 40002]))
            self.enterContext(patch.object(fixtures, "ready_rustfs"))

    def create(self, args: list[str], env: dict[str, str]) -> str:
        for key in (args[index + 1] for index, arg in enumerate(args) if arg == "--env"):
            self.assertFalse(env[key] in " ".join(args), "credential on Docker command line")
        identifier = output(args, env=env).strip() if self.real else f"fixture-{len(self.containers)}"
        self.containers[identifier] = args[args.index("--label") + 1]
        return identifier

    def docker(self, args: list[str], *, env: dict[str, str] | None = None) -> str:
        action = args[1]
        if action == "create":
            assert env is not None
            return self.create(args, env)
        if self.real:
            return output(args, env=env)
        if action == "ps":
            return "\n".join(key for key, label in self.containers.items() if args[-1] == f"label={label}")
        if action == "port":
            return "127.0.0.1:40003"
        if action == "rm":
            self.assertIn("-fv", args)
            del self.containers[args[-1]]
        return ""

    def active(self) -> set[str]:
        if not self.real:
            return set(self.containers)
        return {
            key for key in self.containers if run(["docker", "inspect", key], capture=True, check=False).returncode == 0
        }

    def connection(self, env: dict[str, str]) -> tuple[str, str, Path]:
        port, password = env[fixtures.POSTGRES].split(":")
        digest = hashlib.sha256(password.encode()).hexdigest()[:32]
        return port, password, Path(env["TMPDIR"]) / f"prism3d_{digest}-{port}"

    def test_overlapping_jobs_have_distinct_servers_and_teardown_only_their_own(self) -> None:
        log = StringIO()
        with redirect_stdout(log), pg.job_postgres({}) as first:
            port, password, directory = self.connection(first)
            original = self.active()
            self.assertEqual(len(original), 1)
            with pg.job_postgres({}) as second:
                other_port, other_password, other_dir = self.connection(second)
                self.assertEqual(len(self.active()), 2)
                self.assertNotEqual(port, other_port)
                self.assertNotEqual(password, other_password)
                self.assertNotEqual(directory, other_dir)
            self.assertEqual(self.active(), original)
            self.assertFalse(other_dir.exists())
            self.assertEqual(directory.stat().st_mode & 0o777, 0o700)
        self.assertFalse(directory.exists())
        self.assertEqual(self.active(), set())
        for secret in (password, other_password):
            self.assertNotIn(secret, log.getvalue())

    def test_setup_failure_after_creation_removes_the_server(self) -> None:
        with patch.object(pg, "ready_port", side_effect=ToolError("unavailable")):
            self.assertEqual(pg.main([sys.executable, "-c", "raise SystemExit(4)"]), 1)
        self.assertEqual(self.active(), set())

    def test_rustfs_only_job_never_starts_postgres_or_passes_credentials_to_cargo(self) -> None:
        with fixtures.job_rustfs({}) as env:
            self.assertEqual(set(env), {"PRISM3D_TEST_RUSTFS"})
            identifier, nonce = env[fixtures.RUSTFS].split(":")
            self.assertEqual(self.active(), {identifier})
            self.assertEqual(self.containers[identifier], f"prism3d.test-rustfs={nonce}")
        self.assertEqual(self.active(), set())

    def test_rustfs_deadline_failure_and_child_failure_leave_a_sibling_alive(self) -> None:
        with fixtures.job_rustfs({}) as first:
            sibling = first[fixtures.RUSTFS].split(":")[0]
            with patch.object(fixtures, "STARTUP_SECONDS", 0), patch.object(fixtures, "ready_rustfs", ready_rustfs):
                self.assertEqual(fixtures.main([sys.executable, "-c", "raise SystemExit(17)"]), 1)
            self.assertEqual(self.active(), {sibling})
            self.assertEqual(fixtures.main([sys.executable, "-c", "raise SystemExit(17)"]), 17)
            self.assertEqual(self.active(), {sibling})
        self.assertEqual(self.active(), set())

    def test_cancellation_removes_both_servers_even_if_the_test_process_is_gone(self) -> None:
        with self.assertRaises(SystemExit) as stopped, pg.job_postgres({}), fixtures.job_rustfs({}):
            self.assertEqual(len(self.active()), 2)
            tee([sys.executable, "-c", "import os, signal; os.kill(os.getppid(), signal.SIGTERM)"], os.environ)
        self.assertEqual(stopped.exception.code, 128 + signal.SIGTERM)
        self.assertEqual(self.active(), set())

    def test_a_cancelled_fallback_can_clean_up_without_the_rust_destructor(self) -> None:
        with self.assertRaises(SystemExit), fixtures.fallback_control({}) as env:
            self.assertNotIn(fixtures.POSTGRES, env)
            label = f"prism3d.test-postgres={env['PRISM3D_TEST_POSTGRES_LABEL']}"
            args = ["docker", "create", "--label", label, "--env", "POSTGRES_PASSWORD", "postgres:17-alpine"]
            self.docker(args, env={**os.environ, "POSTGRES_PASSWORD": "unused-for-stopped-container"})
            label = f"prism3d.test-rustfs={env['PRISM3D_TEST_RUSTFS_LABEL']}"
            self.docker(
                ["docker", "create", "--label", label, fixtures.IMAGE.read_text().strip()], env=dict(os.environ)
            )
            self.assertEqual(len(self.active()), 2)
            signal.raise_signal(signal.SIGTERM)
        self.assertEqual(self.active(), set())

    def test_lost_create_response_does_not_leak_a_stopped_container(self) -> None:
        def interrupt(args: list[str], *, env: dict[str, str] | None = None) -> str:
            response = self.docker(args, env=env)
            if args[1] == "create":
                signal.raise_signal(signal.SIGINT)
            return response

        for wrap in (pg.main, fixtures.main):
            with patch.object(fixtures, "output", side_effect=interrupt), self.assertRaises(SystemExit) as stopped:
                wrap([sys.executable, "-c", "raise SystemExit(4)"])
            self.assertEqual(stopped.exception.code, 128 + signal.SIGINT)
            self.assertEqual(self.active(), set())

    def test_child_failure_is_propagated_after_teardown(self) -> None:
        self.assertEqual(pg.main([sys.executable, "-c", "raise SystemExit(17)"]), 17)
        self.assertEqual(self.active(), set())

    def test_termination_during_a_child_cleans_up_and_restores_the_handler(self) -> None:
        previous = signal.getsignal(signal.SIGTERM)
        with self.assertRaises(SystemExit) as stopped:
            pg.main([sys.executable, "-c", "import os, signal; os.kill(os.getppid(), signal.SIGTERM)"])
        self.assertEqual(stopped.exception.code, 128 + signal.SIGTERM)
        self.assertEqual(signal.getsignal(signal.SIGTERM), previous)
        self.assertEqual(self.active(), set())

    def test_tee_cancels_even_a_grandchild_holding_the_pipe_after_cargo_exits(self) -> None:
        with socket.create_server(("127.0.0.1", 0)) as listener:
            listener.settimeout(3)
            command = [sys.executable, "-c", HOLD_PIPE, str(listener.getsockname()[1])]
            with self.assertRaises(SystemExit), pg.job_postgres(os.environ) as env:
                tee(command, env)
            with listener.accept()[0] as probe:
                probe.settimeout(3)
                self.assertEqual(probe.recv(5, socket.MSG_WAITALL), b"ready")
                self.assertEqual(probe.recv(1), b"")
        self.assertEqual(self.active(), set())

    def test_tee_preserves_both_streams_and_the_child_status(self) -> None:
        command = [sys.executable, "-c", "import os; os.write(1,b'1\\n'); os.write(2,b'2\\n'); raise SystemExit(9)"]
        with TextIOWrapper(BytesIO()) as stream, redirect_stdout(stream):
            status, lines = tee(command, os.environ)
            stream.seek(0)
            self.assertEqual(stream.read(), "1\n2\n")
        self.assertEqual((status, lines), (9, ["1", "2"]))
