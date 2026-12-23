"""Check install, upgrade, recreate and restore of the two Compose packages. Builds images and starts containers.

Exercises new, isolated Compose projects, not a running installation. Use --images only for local
builds of this checkout's prism3d and filament targets.
"""

import base64
import hashlib
import json
import os
import secrets
import sys
import tempfile
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum
from pathlib import Path

from tools.packaging.checks import (
    Findings,
    Problem,
    at,
    exit_on_signals,
    keys,
    mapping,
    read_into,
    require,
    sequence,
    write_from,
)
from tools.process import ROOT, ToolError, exit_status, output, run

USAGE = "Usage: python3 -m tools.packaging.recovery [--images PRISM3D_IMAGE FILAMENT_IMAGE]"
ADMIN = ["-H", "X-Prism3D-Role: admin", "-H", "X-Prism3D-Profile: aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"]
PRIVATE = """services:
  proxy:
    ports: !reset []
networks:
  default:
    internal: true
"""
INVENTORY = """WITH shelf AS (
  INSERT INTO places (id, kind, name) VALUES (gen_random_uuid(), 'shelf', 'Recovery shelf')
  RETURNING id
)
INSERT INTO spools (id, place_id, remaining_weight_grams) SELECT gen_random_uuid(), id, 417 FROM shelf;
"""


@dataclass(frozen=True)
class Package:
    """One Compose package and the migration history it starts from."""

    name: str
    files: tuple[str, ...]
    services: tuple[str, ...]
    database: str
    port: int
    other_mode: str
    baseline: str
    history: str
    version: int
    schema: tuple[bool, bool, bool]


WORKSHOP = Package(
    name="workshop",
    files=("compose.yaml", "compose.no-projects.yaml"),
    services=("filament", "postgres", "prism3d", "proxy", "workshop-schema"),
    database="prism3d",
    port=8080,
    other_mode="standalone",
    baseline="crates/prism3d/migrations/0001_workshop.sql",
    history="_sqlx_migrations",
    version=1,
    schema=(True, True, False),
)
STANDALONE = Package(
    name="standalone",
    files=("compose.filament.yaml",),
    services=("filament", "postgres", "proxy"),
    database="filament",
    port=8081,
    other_mode="bundled",
    baseline="crates/filament-service/migrations/standalone/0000_filament_tables.sql",
    history="_filament_migrations",
    version=0,
    schema=(False, False, True),
)


class Rule(Enum):
    PROJECT_NAME = "the project must have the disposable name"
    SERVICES = "unexpected set of services"
    PUBLISHED = "no service may publish a port or use another network mode"
    NETWORK_INTERNAL = "the default network must be internal"
    SHARED_RESOURCE = "every network and volume must belong to this project"
    POSTGRES_VOLUME = "Postgres must keep its data in the postgres_data volume"
    APP_SOURCE = "the app must be built from this checkout and use the package's database URL"
    REUSED = "refusing to reuse an existing project"
    FILAMENT_DEPENDENCIES = "starting bundled Filament alone must prepare only its database and workshop schema"
    SCHEMA = "wrong database schema"
    WRITE_ALLOWED = "expected a forbidden write"
    INVENTORY_NOT_EMPTY = "expected an empty inventory"
    INVENTORY_CHANGED = "missing or changed inventory"
    LABELS_CHANGED = "inventory labels changed"
    MODE_ACCEPTED = "expected Filament to refuse this mode"
    BASELINE_NOT_APPLIED = "the image did not apply this checkout's baseline migration"


@dataclass(frozen=True)
class Images:
    workshop: str
    filament: str


def images(argv: Sequence[str]) -> Images | None:
    """No arguments builds the images. `--images` reuses two local ones. Anything else is a usage error."""
    if not argv:
        return None
    if len(argv) == 3 and argv[0] == "--images":
        return Images(argv[1], argv[2])
    raise ValueError(USAGE)


def _check_resources(found: Findings, config: object, project: str) -> None:
    """Every network and volume is created by, and named for, this project."""
    for kind in ("networks", "volumes"):
        for name, resource in mapping(at(config, kind)).items():
            private = not at(resource, "external") and str(at(resource, "name")).startswith(f"{project}_")
            found.expect(Rule.SHARED_RESOURCE, private, name)


def _check_apps(found: Findings, services: dict[str, object], url: str) -> None:
    """Each app is built from this checkout and uses the package's own database."""
    for app in ("filament", "prism3d", "workshop-schema"):
        if app in services:
            source = at(services, app, "image") is None and at(services, app, "environment", "DATABASE_URL") == url
            found.expect(Rule.APP_SOURCE, source, app)


def check_isolation(config: object, project: str, package: Package) -> list[Problem]:
    """The package as rendered for this run touches nothing outside its own project."""
    found = Findings()
    services = mapping(at(config, "services"))
    found.expect(Rule.PROJECT_NAME, at(config, "name") == project)
    found.expect(Rule.SERVICES, keys(services) == list(package.services))
    for name, service in services.items():
        found.expect(Rule.PUBLISHED, not sequence(at(service, "ports")) and at(service, "network_mode") is None, name)
    found.expect(Rule.NETWORK_INTERNAL, at(config, "networks", "default", "internal"))
    _check_resources(found, config, project)
    data = {"type": "volume", "source": "postgres_data", "target": "/var/lib/postgresql/data"}
    mounted = [{key: at(volume, key) for key in data} for volume in sequence(at(services, "postgres", "volumes"))]
    found.expect(Rule.POSTGRES_VOLUME, data in mounted)
    _check_apps(found, services, f"postgres://{package.database}@postgres/{package.database}")
    return found.problems


def check_unused(*listings: str) -> list[Problem]:
    """Containers, volumes, networks and images under this project's name must not exist yet."""
    found = Findings()
    found.expect(Rule.REUSED, not "".join(listing.strip() for listing in listings))
    return found.problems


def check_schema(package: Package, answer: str) -> list[Problem]:
    """A workshop database has printer and SQLx tables. A standalone one has only Filament's own history."""
    found = Findings()
    found.expect(Rule.SCHEMA, answer.strip().split("|") == ["t" if present else "f" for present in package.schema])
    return found.problems


def check_denied(status: str) -> list[Problem]:
    found = Findings()
    found.expect(Rule.WRITE_ALLOWED, status.strip() == "403", f"HTTP {status.strip()}")
    return found.problems


def check_empty(stock: object) -> list[Problem]:
    found = Findings()
    found.expect(Rule.INVENTORY_NOT_EMPTY, at(stock, "places") == [] and at(stock, "not_placed") == [])
    return found.problems


def _migrated(places: list[object], spools: list[object]) -> bool:
    """Whether the inventory is exactly the one shelf and its one full spool."""
    return (
        len(places) == 1
        and at(places, 0, "name") == "Recovery shelf"
        and len(spools) == 1
        and at(spools, 0, "starting_grams") == 417
        and at(spools, 0, "remaining_grams") == 417
    )


def labels(stock: object) -> tuple[str, str] | None:
    """The label codes of the one migrated shelf and its spool, or None when the inventory is not that."""
    places = sequence(at(stock, "places"))
    spools = sequence(at(places, 0, "spools"))
    place, spool = at(places, 0, "code"), at(spools, 0, "code")
    if not (_migrated(places, spools) and isinstance(place, str) and isinstance(spool, str)):
        return None
    return (place, spool) if (len(place), len(spool)) == (3, 5) else None


def check_inventory(stock: object, original: tuple[str, str] | None) -> list[Problem]:
    """0001_spools backfills starting weight, and 0017 and 0022 assign label codes that must then stay."""
    found = Findings()
    current = labels(stock)
    found.expect(Rule.INVENTORY_CHANGED, current is not None)
    found.expect(Rule.LABELS_CHANGED, current is None or original is None or current == original)
    return found.problems


def check_refusal(status: int, said: str, mode: str, reason: str) -> list[Problem]:
    """A timeout, a Compose error or another startup failure is not a pass."""
    found = Findings()
    found.expect(Rule.MODE_ACCEPTED, status == 1 and reason in said, mode)
    return found.problems


def check_filament_dependencies(services: str) -> list[Problem]:
    found = Findings()
    found.expect(Rule.FILAMENT_DEPENDENCIES, set(services.splitlines()) == {"postgres", "workshop-schema", "filament"})
    return found.problems


class Run:
    """One package in its own disposable Compose project."""

    def __init__(self, package: Package, endpoint: str, tmp: Path) -> None:
        self.package = package
        self.project = f"prism3d-check-{package.name}-{secrets.token_hex(12)}"
        self.tmp = tmp
        self.original: tuple[str, str] | None = None
        session = base64.b64encode(secrets.token_bytes(32)).decode()
        # Keep the local engine and its registry login, not ambient Compose profiles,
        # catalog overrides, providers, settings keys, database URLs or project names.
        self.env = {
            "PATH": os.environ["PATH"],
            "HOME": os.environ["HOME"],
            "TMPDIR": os.environ.get("TMPDIR", "/tmp"),
            "DOCKER_HOST": endpoint,
            "FILAMENT_STANDALONE_SESSION_KEY": session,
            "PRISM3D_SESSION_KEY": session,
        }
        (tmp / "private.yaml").write_text(PRIVATE)

    def compose(self, *arguments: str) -> list[str | Path]:
        files = [part for name in self.package.files for part in ("-f", name)]
        private = self.tmp / "private.yaml"
        return ["docker", "compose", "--env-file", "/dev/null", "-p", self.project, *files, "-f", private, *arguments]

    def do(self, *arguments: str, stdin: str | None = None) -> str:
        return run(self.compose(*arguments), cwd=ROOT, env=self.env, stdin=stdin, capture=True).stdout

    def engine(self, *arguments: str) -> str:
        return output(["docker", *arguments], cwd=ROOT, env=self.env)

    def psql(self, database: str, *arguments: str, stdin: str | None = None) -> str:
        base = ("exec", "-T", "postgres", "psql", "-XqAt", "-v", "ON_ERROR_STOP=1", "-U", self.package.database)
        return self.do(*base, "-d", database, *arguments, stdin=stdin)

    def preflight(self) -> None:
        config = json.loads(self.do("config", "--format", "json"))
        require(self.package.name, check_isolation(config, self.project, self.package))
        require(
            self.project,
            check_unused(
                self.do("ps", "-aq"),
                self.engine("volume", "ls", "-q", "--filter", f"name=^{self.project}_"),
                self.engine("network", "ls", "-q", "--filter", f"name=^{self.project}_"),
                self.engine("image", "ls", "-q", "--filter", f"reference={self.project}-*"),
            ),
        )

    def up(self, *options: str) -> None:
        self.do("up", *options, "-d", "--wait", "--wait-timeout", "120")

    def clean_install(self, build: str) -> None:
        if self.package is WORKSHOP:
            # Wait for Filament's real health check against an empty database, without a server.
            self.up(build, "filament")
            services = self.do("ps", "--all", "--services")
            require(self.package.name, check_filament_dependencies(services))
        self.up(build)

    def stop_apps(self) -> None:
        self.do("stop", "-t", "5", *(name for name in self.package.services if name != "postgres"))

    def empty_database(self, keep_as: str) -> None:
        """Keep the previous database intact. The package URL now reaches a new, empty database on this server."""
        database = self.package.database
        rename = f"ALTER DATABASE {database} RENAME TO {keep_as}"
        self.psql("postgres", "-c", rename, "-c", f"CREATE DATABASE {database} TEMPLATE template0")

    def seed_baseline(self) -> None:
        """Reuse the table definition and just the baseline record from the real SQLx runner.

        Never roll back DDL or erase migrations from a current database.
        """
        package = self.package
        history = self.do(
            "exec", "-T", "postgres", "pg_dump", "-U", package.database, "-s", "-t", package.history, package.database
        )
        digest = hashlib.sha384((ROOT / package.baseline).read_bytes()).hexdigest()
        applied = (
            f"COPY (SELECT * FROM {package.history} WHERE version = {package.version} AND success\n"
            f"    AND encode(checksum, 'hex') = '{digest}') TO STDOUT"
        )
        row = self.psql(package.database, "-c", applied)
        if not row:
            raise ToolError(f"{package.name}: {Rule.BASELINE_NOT_APPLIED.value} ({package.baseline})")
        self.empty_database("clean_install")
        self.psql(package.database, stdin=history)
        self.psql(package.database, "-1", "-f", "-", stdin=(ROOT / package.baseline).read_text())
        self.psql(package.database, "-c", f"COPY {package.history} FROM STDIN", stdin=row)
        self.psql(package.database, stdin=INVENTORY)

    def places(self, *options: str) -> str:
        curl = ("exec", "-T", "filament", "curl", "-q", "--noproxy", "*", "-sS", "--max-time", "10")
        return self.do(*curl, *options, f"http://proxy:{self.package.port}/api/filament/places")

    def denied(self, *headers: str) -> None:
        write = ("-H", "Content-Type: application/json", "-d", '{"kind":"shelf","name":"Guest write"}')
        status = self.places("-o", "/dev/null", "-w", "%{http_code}", *write, *headers)
        require(self.package.name, check_denied(status))

    def verify(self, stage: str) -> None:
        tables = (
            "SELECT to_regclass('printers') IS NOT NULL,\n"
            "    to_regclass('_sqlx_migrations') IS NOT NULL,\n"
            "    EXISTS (SELECT FROM _filament_migrations WHERE version = 0)"
        )
        label = f"{self.package.name} after {stage}"
        require(label, check_schema(self.package, self.psql(self.package.database, "-c", tables)))
        self.denied()
        self.denied(*ADMIN)
        stock = json.loads(self.places("-f"))
        if stage == "fresh":
            require(label, check_empty(stock))
        else:
            require(label, check_inventory(stock, self.original))
            self.original = labels(stock)

    def expect_refusal(self, mode: str, reason: str) -> None:
        command = self.compose("run", "--rm", "-T", "--no-deps", "--entrypoint", "timeout")
        command += ["-e", f"FILAMENT_MODE={mode}", "-e", "PRISM3D_SESSION_KEY", "filament", "45", "filament-service"]
        result = run(command, cwd=ROOT, env=self.env, capture=True, check=False)
        require(self.package.name, check_refusal(result.returncode, result.stdout + result.stderr, mode, reason))

    def check(self, local: Images | None) -> None:
        package = self.package
        print(f"{self.project}: checking isolation")
        self.preflight()
        try:
            if local:
                self.engine("tag", "--", local.filament, f"{self.project}-filament")
                if package is WORKSHOP:
                    for service in ("prism3d", "workshop-schema"):
                        self.engine("tag", "--", local.workshop, f"{self.project}-{service}")
            print(f"{package.name}: clean install")
            self.clean_install("--no-build" if local else "--build")
            self.verify("fresh")

            print(f"{package.name}: migrating inventory from {package.baseline}")
            self.stop_apps()
            self.seed_baseline()
            self.up("--no-build")
            self.verify("upgraded")

            print(f"{package.name}: recreating containers with current images and retained volumes")
            self.up("--no-build", "--force-recreate")
            self.verify("recreated")

            print(f"{package.name}: backup and restore to a fresh database")
            self.stop_apps()
            dump = self.tmp / "stock.dump"
            database = package.database
            write_from(
                self.compose("exec", "-T", "postgres", "pg_dump", "-U", database, "-Fc", database), dump, self.env
            )
            self.empty_database("before_restore")
            restore = self.compose("exec", "-T", "postgres", "pg_restore", "-U", database, "-d", database)
            read_into([*restore, "--exit-on-error"], dump, self.env)
            self.up("--no-build")
            self.verify("restored")

            print(f"{package.name}: rejecting an invalid mode and the other product's migration history")
            self.stop_apps()
            self.expect_refusal("invalid", "FILAMENT_MODE must be")
            self.expect_refusal(package.other_mode, "database migration failed: migration")
        finally:
            down = run(self.compose("down", "-v", "--rmi", "local", "-t", "5"), cwd=ROOT, env=self.env, check=False)
            if down.returncode != 0 and sys.exc_info()[0] is None:
                raise ToolError(f"{package.name}: could not remove {self.project}")


def check(local: Images | None) -> None:
    os.umask(0o077)
    exit_on_signals()
    endpoint = output(["docker", "context", "inspect", "--format", "{{.Endpoints.docker.Host}}"]).strip()
    if not endpoint.startswith("unix://"):
        raise ToolError("Package recovery requires a local Docker socket")
    for package in (WORKSHOP, STANDALONE):
        with tempfile.TemporaryDirectory() as tmp:
            Run(package, endpoint, Path(tmp)).check(local)
    print("Workshop and standalone Filament recovery checks passed")


def main(argv: Sequence[str]) -> int:
    try:
        local = images(argv)
    except ValueError as usage:
        print(usage, file=sys.stderr)
        return 2
    return exit_status(lambda: check(local))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
