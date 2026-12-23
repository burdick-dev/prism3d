"""Check the bundled search boundary. Starts SearXNG and a probe container in a disposable Compose project.

Does not build Projects or query a search engine.
"""

import json
import os
import sys
import tempfile
from collections.abc import Sequence
from enum import Enum
from pathlib import Path

from tools.packaging.checks import Findings, Problem, at, exit_on_signals, mapping, require
from tools.process import ROOT, exit_status, output, run

# The probe needs a curl with Unix socket support but no app or bucket server.
PROBE_IMAGE = "curlimages/curl:8.18.0"


class Rule(Enum):
    PUBLISHED_PORT = "SearXNG must not publish a port"
    SHARED_NETWORK = "SearXNG must not share a network with another service"


def check_boundary(config: object) -> list[Problem]:
    """Search is reached over its socket only: no published port and no network in common with anything."""
    found = Findings()
    services = mapping(at(config, "services"))
    search = services.get("searxng")
    found.expect(Rule.PUBLISHED_PORT, not at(search, "ports"))
    networks = set(mapping(at(search, "networks")))
    for name, service in services.items():
        if name != "searxng":
            found.expect(Rule.SHARED_NETWORK, not networks & set(mapping(at(service, "networks"))), name)
    return found.problems


def probe_override(image: str) -> dict[str, object]:
    """Use the Projects UID and mounts with a curl-only probe image."""
    projects = {
        "image": image,
        "user": "10001:999",
        "entrypoint": ["sleep", "infinity"],
        "healthcheck": {"disable": True},
    }
    return {"services": {"projects": projects}, "networks": {"project_search": {"internal": True}}}


def check() -> None:
    base: list[str | Path] = ["docker", "compose", "--env-file", "/dev/null", "-f", ROOT / "compose.yaml"]
    with tempfile.TemporaryDirectory() as fixture:
        override = Path(fixture) / "override.json"
        override.write_text(json.dumps(probe_override(PROBE_IMAGE)))
        compose: list[str | Path] = [*base, "-f", override, "-p", f"prism3d-project-search-check-{os.getpid()}"]
        require("bundled search", check_boundary(json.loads(output([*compose, "config", "--format", "json"]))))

        def check_search() -> None:
            run([*compose, "up", "--no-build", "--wait", "--wait-timeout", "60", "-d", "searxng"])
            probe = ["curl", "-fsS", "--max-time", "5", "--unix-socket", "/run/project-search/searxng.sock"]
            run([*compose, "exec", "-T", "projects", *probe, "http://localhost/healthz"])

        try:
            run([*compose, "up", "--no-build", "--no-deps", "-d", "projects"])
            check_search()
            # Projects must also reconnect if search dies without cleaning up its socket.
            run([*compose, "kill", "-s", "SIGKILL", "searxng"])
            check_search()
        finally:
            run([*compose, "down", "-v", "-t", "1"], check=False)


def main(argv: Sequence[str]) -> int:
    if argv:
        print("Usage: python3 -m tools.packaging.project_search", file=sys.stderr)
        return 2
    exit_on_signals()
    return exit_status(check)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
