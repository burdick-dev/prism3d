"""Check the optional workshop collector. Starts it against disposable HTTP and OTLP fixtures only.

No real collector, workshop or network destination is contacted.
"""

import json
import os
import re
import secrets
import sys
import tempfile
import time
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

from tools.packaging.checks import (
    Findings,
    Problem,
    at,
    environment,
    exit_on_signals,
    keys,
    mapping,
    require,
    succeeds,
)
from tools.process import ROOT, ToolError, exit_status, output, run

OTLP_HOST = "sink:4318"
PROBED = ("prism3d:8080/health", "filament:8080/api/filament/health", "proxy:8080/health")
ATTEMPTS = 40
SINK = """--config=yaml:
receivers:
  otlp:
    protocols:
      http:
        endpoint: 0.0.0.0:4318
        tls: {cert_file: /cert, key_file: /key}
exporters:
  debug: {verbosity: detailed}
service:
  pipelines:
    metrics: {receivers: [otlp], exporters: [debug]}
"""


class Rule(Enum):
    ON_BY_DEFAULT = "telemetry must be off unless its overlay is added"
    MISSING_DESTINATION_ACCEPTED = "telemetry accepted a missing OTLP destination"
    PUBLISHED_PORT = "the collector must publish no port"
    COLLECTOR_NETWORK = "the collector must be on the health network only"
    HEALTH_NETWORK = "only the printer service, Filament, the proxy and the collector may be on the health network"
    NOT_PROBED = "the collector did not report this health address"
    NO_STATUS = "the collector did not report httpcheck.status"
    NO_DURATION = "the collector did not report httpcheck.duration"
    PRIVATE_DETAIL = "health metrics included a response body, header or raw error"


def check_default(config: object) -> list[Problem]:
    found = Findings()
    found.expect(Rule.ON_BY_DEFAULT, at(config, "services", "telemetry") is None)
    return found.problems


def check_overlay(config: object) -> list[Problem]:
    """With the overlay, the collector is private and shares a network only with what it probes."""
    found = Findings()
    services = mapping(at(config, "services"))
    probed = sorted(name for name, service in services.items() if "health" in mapping(at(service, "networks")))
    found.expect(Rule.PUBLISHED_PORT, at(services, "telemetry", "ports") is None)
    found.expect(Rule.COLLECTOR_NETWORK, keys(at(services, "telemetry", "networks")) == ["health"])
    found.expect(Rule.HEALTH_NETWORK, probed == ["filament", "prism3d", "proxy", "telemetry"])
    return found.problems


@dataclass(frozen=True)
class Images:
    collector: str
    proxy: str


def images(config: object) -> Images:
    collector = at(config, "services", "telemetry", "image")
    proxy = at(config, "services", "proxy", "image")
    if not isinstance(collector, str) or not isinstance(proxy, str):
        raise ToolError("health telemetry: the overlay names no collector or proxy image")
    return Images(collector, proxy)


def fixtures(found: Images, cert: Path, key: Path, user: str) -> dict[str, object]:
    """A stand-in for the three probed services that always fails, and a TLS receiver that prints what arrives."""
    respond = ["caddy", "respond", "--listen", ":8080", "--status", "503"]
    respond += ["--header", "X-Private: private-header", "private-body"]
    return {
        "networks": {"health": {"internal": True}},
        "services": {
            "telemetry": {"environment": {"SSL_CERT_FILE": "/cert"}, "volumes": [f"{cert}:/cert:ro"]},
            "probes": {
                "image": found.proxy,
                "networks": {"health": {"aliases": ["prism3d", "filament", "proxy"]}},
                "command": respond,
            },
            "sink": {
                "image": found.collector,
                "networks": ["health"],
                "user": user,
                "volumes": [f"{cert}:/cert:ro", f"{key}:/key:ro"],
                "command": [SINK],
            },
        },
    }


@dataclass(frozen=True)
class Received:
    """What the receiver's log shows the collector sent."""

    failures: int
    addresses: frozenset[str]
    status: bool
    duration: bool
    private: bool


def received(log: str) -> Received:
    return Received(
        failures=sum("http.status_code: Int(503)" in line for line in log.splitlines()),
        addresses=frozenset(address for address in PROBED if f"http://{address}" in log),
        status="httpcheck.status" in log,
        duration="httpcheck.duration" in log,
        private=re.search(r"private-body|private-header|error\.message", log) is not None,
    )


def complete(seen: Received) -> bool:
    """Whether all three failing probes have arrived, so the metrics can be judged."""
    return seen.failures >= 3


def check_received(seen: Received) -> list[Problem]:
    """Every address is reported with its status and duration, and nothing private leaves the workshop."""
    found = Findings()
    for address in PROBED:
        found.expect(Rule.NOT_PROBED, address in seen.addresses, address)
    found.expect(Rule.NO_STATUS, seen.status)
    found.expect(Rule.NO_DURATION, seen.duration)
    found.expect(Rule.PRIVATE_DETAIL, not seen.private)
    return found.problems


def check() -> None:
    env = environment({"PRISM3D_OTLP_HOST": OTLP_HOST})
    base = ["docker", "compose", "--env-file", "/dev/null", "-p", f"prism3d-health-check-{secrets.token_hex(8)}"]
    base += ["-f", "compose.yaml"]
    overlay = [*base, "-f", "compose.telemetry.yaml"]

    def config(command: Sequence[str | Path]) -> object:
        return json.loads(output([*command, "config", "--format", "json"], cwd=ROOT, env=env))

    require("health telemetry", check_default(config(base)))
    missing = succeeds([*overlay, "config", "-q"], env={**env, "PRISM3D_OTLP_HOST": ""})
    require("health telemetry", [Problem(Rule.MISSING_DESTINATION_ACCEPTED)] if missing else [])
    rendered = config(overlay)
    require("health telemetry", check_overlay(rendered))

    with tempfile.TemporaryDirectory() as fixture:
        cert, key = Path(fixture) / "cert", Path(fixture) / "key"
        request = ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1", "-subj", "/CN=sink"]
        run([*request, "-addext", "subjectAltName=DNS:sink", "-keyout", key, "-out", cert], capture=True)
        cert.chmod(0o644)  # The collector's non-root UID needs only the public certificate.
        override = Path(fixture) / "fixtures.json"
        override.write_text(json.dumps(fixtures(images(rendered), cert, key, f"{os.getuid()}:{os.getgid()}")))
        compose: list[str | Path] = [*overlay, "-f", override]

        def step(*arguments: str) -> str:
            return run([*compose, *arguments], cwd=ROOT, env=env, capture=True).stdout

        if step("ps", "-aq").strip():
            raise ToolError("health telemetry: refusing to reuse an existing Compose project")
        try:
            step("run", "--rm", "--no-deps", "telemetry", "validate", "--config=/etc/otelcol-contrib/health.yaml")
            step("up", "-d", "--no-deps", "--no-build", "probes", "sink")
            step("up", "-d", "--no-deps", "--no-build", "telemetry")
            for _ in range(ATTEMPTS):
                logs = run([*compose, "logs", "sink"], cwd=ROOT, env=env, capture=True)
                seen = received(logs.stdout + logs.stderr)
                if complete(seen):
                    require("health telemetry", check_received(seen))
                    return
                time.sleep(1)
            run([*compose, "logs"], cwd=ROOT, env=env, check=False)
            raise ToolError("health telemetry: the collector did not report three failing probes in time")
        finally:
            run([*compose, "down", "-t", "1", "-v"], cwd=ROOT, env=env, check=False)


def main(argv: Sequence[str]) -> int:
    if argv:
        print("Usage: python3 -m tools.packaging.health_telemetry", file=sys.stderr)
        return 2
    exit_on_signals()
    return exit_status(check)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
