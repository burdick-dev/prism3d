"""Check bundled Projects storage provisioning. Starts RustFS and a probe container in a disposable Compose project.

Exercises the real dependency graph and mounts without building the Projects app.
"""

import json
import os
import sys
import tempfile
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

from tools.packaging.checks import Findings, Problem, exit_on_signals, require
from tools.process import ROOT, exit_status, output, run

UNREADABLE = "RUSTFS_SECRET_KEY_FILE points to an unreadable file"

# The scripts below run inside the storage containers, so their variables expand there.
BUCKET = """
test "$(stat -c %a "$(dirname "$RUSTFS_ACCESS_KEY_FILE")")" = 700
test "$(stat -c %a "$RUSTFS_ACCESS_KEY_FILE")" = 600
test "$(stat -c %a "$RUSTFS_SECRET_KEY_FILE")" = 600
test -z "${RUSTFS_ACCESS_KEY+x}${RUSTFS_SECRET_KEY+x}"
test ! -e /run/project-settings/credentials/key
test "$(curl -s -o /dev/null -w "%{http_code}" http://127.0.0.1:9000/prism3d-projects)" = 403
sha256sum "$RUSTFS_ACCESS_KEY_FILE" "$RUSTFS_SECRET_KEY_FILE"
"""
SETTINGS_KEY = """
key=/run/project-settings/credentials/key
test "$(stat -c %a "$(dirname "$key")")" = 700
test "$(stat -c %a "$key")" = 600
test "$(stat -c %u "$key")" = 10001
grep -qE "^[0-9a-f]{64}$" "$key"
sha256sum "$key"
"""
LOSE_SETTINGS_KEY = """
key=/run/project-settings/credentials/key
mv "$key" "$key.saved"
sh /provision-project-storage.sh
test ! -e "$key"
mv "$key.saved" "$key"
"""
DAMAGE_PAIR = "rm /run/project-storage/credentials/secret-key"
SURVIVOR = """
test ! -e /run/project-storage/credentials/secret-key
sha256sum /run/project-storage/credentials/access-key
"""
PROBE = """test -s "$$PROJECT_BUILTIN_S3_CREDENTIALS_DIR/access-key"
test -s "$$PROJECT_STORAGE_SETTINGS_KEY_FILE"
exec sleep infinity
"""


class Rule(Enum):
    CREDENTIALS_CHANGED = "bundled Projects storage credentials changed after recreating the containers"
    INCOMPLETE_PAIR_ACCEPTED = "the initializer did not reject the incomplete credential pair"
    STORAGE_STARTED = "RustFS did not fail closed on the missing credential"
    KEY_REPLACED = "the initializer replaced a surviving key"


@dataclass(frozen=True)
class Fingerprint:
    """A file's digest as sha256sum printed it. The key itself never leaves its container."""

    digest: str
    path: str


def fingerprints(listing: str) -> list[Fingerprint]:
    return [Fingerprint(*line.split(None, 1)) for line in listing.splitlines() if line.strip()]


@dataclass(frozen=True)
class State:
    status: str
    exit_code: int


def state(inspected: str) -> State:
    status, code = inspected.split()
    return State(status, int(code))


def probe_override(image: str) -> dict[str, object]:
    """Stand in for Projects with a container that only checks it received both credentials."""
    projects = {
        "image": image,
        "user": "10001:10001",
        "entrypoint": ["/bin/sh", "-ec"],
        "command": [PROBE],
        "healthcheck": {"test": ["CMD", "true"]},
        "restart": "no",
    }
    return {"services": {"projects": projects, "rustfs": {"restart": "no"}}}


def check_retained(
    before: Sequence[Fingerprint],
    after: Sequence[Fingerprint],
    settings_before: Sequence[Fingerprint],
    settings_after: Sequence[Fingerprint],
) -> list[Problem]:
    """Recreating RustFS and its initializer keeps the storage pair and the Settings key."""
    found = Findings()
    found.expect(
        Rule.CREDENTIALS_CHANGED, list(before) == list(after) and list(settings_before) == list(settings_after)
    )
    return found.problems


def check_failed_closed(initializer: State, storage: State, storage_reported_unreadable: bool) -> list[Problem]:
    """With half a pair, the initializer exits 1 and RustFS refuses to start, saying why."""
    found = Findings()
    found.expect(Rule.INCOMPLETE_PAIR_ACCEPTED, initializer == State("exited", 1))
    found.expect(Rule.STORAGE_STARTED, storage == State("exited", 1) and storage_reported_unreadable)
    return found.problems


def check_survivors(
    before: Sequence[Fingerprint],
    remaining: Sequence[Fingerprint],
    settings_before: Sequence[Fingerprint],
    settings_now: Sequence[Fingerprint],
) -> list[Problem]:
    """The surviving access key and the Settings key are the ones from before the damage."""
    found = Findings()
    found.expect(Rule.KEY_REPLACED, list(remaining) == list(before[:1]) and list(settings_now) == list(settings_before))
    return found.problems


def check() -> None:
    base: list[str | Path] = ["docker", "compose", "--env-file", "/dev/null", "-f", ROOT / "compose.yaml"]
    image = output([*base, "config", "--images", "project-storage-init"]).strip()
    with tempfile.TemporaryDirectory() as fixture:
        override = Path(fixture) / "override.json"
        override.write_text(json.dumps(probe_override(image)))
        # The credentials-only probe never runs project-service. Retain its
        # initializer dependency but do not build or start the schema job or databases.
        skip_databases = Path(fixture) / "skip-databases.yaml"
        skip_databases.write_text(
            "services:\n  projects:\n    depends_on:\n"
            "      projects-postgres: !reset null\n      workshop-schema: !reset null\n"
        )
        compose: list[str | Path] = [
            *base,
            "-f",
            override,
            "-f",
            skip_databases,
            "-p",
            f"prism3d-project-storage-check-{os.getpid()}",
        ]
        initializer = [*compose, "run", "--rm", "-T", "--entrypoint", "/bin/sh", "project-storage-init"]

        def check_bucket(*recreate: str) -> list[Fingerprint]:
            # RustFS's authenticated health check waits for bootstrap, not just the S3 listener.
            run([*compose, "up", "-d", "--no-build", "--wait", "--wait-timeout", "60", *recreate, "projects", "rustfs"])
            return fingerprints(output([*compose, "exec", "-T", "rustfs", "sh", "-eu", "-c", BUCKET]))

        def check_settings_key() -> list[Fingerprint]:
            return fingerprints(output([*initializer, "-eu", "-c", SETTINGS_KEY]))

        def container_state(service: str) -> State:
            container = output([*compose, "ps", "-aq", service]).strip()
            return state(output(["docker", "inspect", "--format", "{{.State.Status}} {{.State.ExitCode}}", container]))

        try:
            # Keep the fingerprints local, and recreate both RustFS and its initializer.
            before = check_bucket()
            settings_before = check_settings_key()
            run([*compose, "rm", "-f", "project-storage-init"])
            after = check_bucket("--force-recreate")
            require("Projects storage", check_retained(before, after, settings_before, check_settings_key()))

            # Losing the independent Settings key must not silently replace it or prevent local storage startup.
            run([*initializer, "-eu", "-c", LOSE_SETTINGS_KEY])

            # Cold restart with a damaged pair: a failed init must not block Projects.
            run([*compose, "stop", "-t", "1"])
            run([*compose, "rm", "-f", "project-storage-init", "projects", "rustfs"])
            run([*initializer, "-ec", DAMAGE_PAIR])
            run([*compose, "up", "-d", "--no-build", "projects", "rustfs"])
            run([*compose, "exec", "-T", "projects", "true"])
            run([*compose, "up", "-d", "--no-build", "--no-deps", "--wait", "--wait-timeout", "30", "projects"])
            logs = run([*compose, "logs", "rustfs"], capture=True)
            require(
                "Projects storage",
                check_failed_closed(
                    container_state("project-storage-init"),
                    container_state("rustfs"),
                    UNREADABLE in logs.stdout + logs.stderr,
                ),
            )
            remaining = fingerprints(output([*initializer, "-eu", "-c", SURVIVOR]))
            require("Projects storage", check_survivors(before, remaining, settings_before, check_settings_key()))
        finally:
            run([*compose, "down", "-v", "-t", "1"], check=False)
    print(
        "Bundled Projects storage bootstrapped a private bucket and retained its keys. "
        "An incomplete pair blocked RustFS, not Projects."
    )


def main(argv: Sequence[str]) -> int:
    if argv:
        print("Usage: python3 -m tools.packaging.project_storage", file=sys.stderr)
        return 2
    exit_on_signals()
    return exit_status(check)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
