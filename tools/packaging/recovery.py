"""Check install, upgrade, recreate and restore of the two Compose packages. Builds images and starts containers.

Exercises new, isolated Compose projects, not a running installation. Use --images only for local
builds of this checkout's prism3d, filament and projects targets.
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

USAGE = "Usage: python3 -m tools.packaging.recovery [--images PRISM3D_IMAGE FILAMENT_IMAGE PROJECTS_IMAGE]"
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
FILAMENT_URL = "PRISM3D_FILAMENT_DATABASE_URL"
PRODUCTION_URL = "PRISM3D_PRODUCTION_DATABASE_URL"
FILAMENT_BASELINE = "crates/filament-service/migrations/standalone/0000_filament_tables.sql"
DISCOVER_PROFILE = "2f3ff858-f3d6-41d9-95ad-f843b41c5edb"
QUEUE_REQUEST = "749820b3-c6a2-4860-9385-b0b95725f4ae"
QUEUE_FIXTURE = f"""WITH demand AS (
  INSERT INTO submissions (submitter, grant_revision, submission_key)
  VALUES (gen_random_uuid(), gen_random_uuid(), gen_random_uuid()) RETURNING id
)
INSERT INTO plate_requests (id, submission_id, artifact_id, copies, requirements)
SELECT '{QUEUE_REQUEST}', id, gen_random_uuid(), 2, '{{"format":"gcode"}}' FROM demand;
"""
TABLES = (
    "printers",
    "_sqlx_migrations",
    "projects",
    "_project_migrations",
    "places",
    "spools",
    "drying_entries",
    "drying_entry_spools",
    "_filament_migrations",
    "plate_requests",
)
SCHEMA_QUERY = "SELECT " + ", ".join(f"to_regclass('public.{table}') IS NOT NULL" for table in TABLES)


@dataclass(frozen=True)
class Database:
    """A dedicated Postgres service and the migration history it starts from."""

    service: str
    name: str
    volume: str
    baseline: tuple[str, ...]
    history: str
    version: int = 0

    @property
    def url(self) -> str:
        return f"postgres://{self.name}@{self.service}/{self.name}"

    def baseline_sql(self) -> bytes:
        return b"\n".join((ROOT / path).read_bytes() for path in self.baseline)


HOST = Database(
    "postgres", "prism3d", "postgres_data", ("crates/prism3d/migrations/0000_workshop.sql",), "_sqlx_migrations"
)
MOUNTED = Database(
    "filament-postgres",
    "filament",
    "filament_data",
    (FILAMENT_BASELINE, "crates/filament-service/migrations/bundled/source.sql.inc"),
    "_filament_migrations",
)
LOCAL = Database("postgres", "filament", "postgres_data", (FILAMENT_BASELINE,), "_filament_migrations")
PROJECTS = Database(
    "projects-postgres",
    "projects",
    "projects_data",
    ("apps/projects/service/migrations/0001_discover_settings.sql",),
    "_project_migrations",
    1,
)
PRODUCTION = Database(
    "production-postgres",
    "production",
    "production_data",
    ("apps/production/service/migrations/0001_queue.sql",),
    "_sqlx_migrations",
    1,
)


@dataclass(frozen=True)
class Package:
    """One Compose package and the databases it installs."""

    name: str
    files: tuple[str, ...]
    services: tuple[str, ...]
    app: str
    port: int
    inventory: Database
    host: Database | None = None

    @property
    def databases(self) -> tuple[Database, ...]:
        return (self.inventory,) if self.host is None else (self.host, self.inventory, PROJECTS, PRODUCTION)


WORKSHOP = Package(
    name="workshop",
    files=("compose.yaml", "deploy/compose/no-searxng.yaml"),
    services=(
        "filament-postgres",
        "postgres",
        "prism3d",
        "production-postgres",
        "project-storage-init",
        "projects",
        "projects-postgres",
        "proxy",
        "rustfs",
        "workshop-schema",
    ),
    app="prism3d",
    port=8080,
    inventory=MOUNTED,
    host=HOST,
)
STANDALONE = Package(
    name="standalone",
    files=("compose.filament.yaml",),
    services=("filament", "postgres", "proxy"),
    app="filament",
    port=8081,
    inventory=LOCAL,
)


class Rule(Enum):
    PROJECT_NAME = "the project must have the disposable name"
    SERVICES = "unexpected set of services"
    PUBLISHED = "no service may publish a port or join a network outside this project"
    NETWORK_INTERNAL = "the default network must be internal"
    SHARED_RESOURCE = "every network and volume must belong to this project"
    POSTGRES_VOLUME = "Postgres must keep its data in its own volume"
    POSTGRES_IDENTITY = "Postgres must have the expected database and role"
    FILAMENT_NETWORK = "only Filament Postgres and its consumers may join the private filament_database network"
    PROJECTS_NETWORK = "only Projects and its Postgres may join the private projects_database network"
    PRODUCTION_NETWORK = "only Production Postgres and its consumers may join the private production_database network"
    APP_SOURCE = "the app must be built from this checkout and use the package's database URL"
    REUSED = "refusing to reuse an existing project"
    MIGRATION_DEPENDENCIES = "migration-only startup must start only workshop-schema and the databases it migrates"
    SCHEMA = "wrong database schema"
    QUEUE_CHANGED = "missing or changed Production queue request"
    WRITE_ALLOWED = "expected a forbidden write"
    INVENTORY_NOT_EMPTY = "expected an empty inventory"
    INVENTORY_CHANGED = "missing or changed inventory"
    LABELS_CHANGED = "inventory labels changed"
    DISCOVER_CHANGED = "Projects did not retain the saved Discover profile"
    START_ACCEPTED = "expected startup to fail for the stated reason"
    BASELINE_NOT_APPLIED = "the image did not apply this checkout's baseline migration"


@dataclass(frozen=True)
class Images:
    workshop: str
    filament: str
    projects: str


def images(argv: Sequence[str]) -> Images | None:
    """No arguments builds the images. `--images` reuses three local ones."""
    if not argv:
        return None
    if len(argv) == 4 and argv[0] == "--images":
        return Images(argv[1], argv[2], argv[3])
    raise ValueError(USAGE)


def _check_resources(found: Findings, config: object, project: str) -> None:
    """Every network and volume is created by, and named for, this project."""
    for kind in ("networks", "volumes"):
        for name, resource in mapping(at(config, kind)).items():
            private = not at(resource, "external") and str(at(resource, "name")).startswith(f"{project}_")
            found.expect(Rule.SHARED_RESOURCE, private, name)


def _check_apps(found: Findings, services: dict[str, object], package: Package) -> None:
    """Each app is built from this checkout and uses the package's own database."""
    if package.host:
        workshop = {
            "DATABASE_URL": package.host.url,
            FILAMENT_URL: package.inventory.url,
            PRODUCTION_URL: PRODUCTION.url,
        }
        apps = {package.app: workshop, "workshop-schema": workshop, "projects": {"DATABASE_URL": PROJECTS.url}}
    else:
        apps = {package.app: {"DATABASE_URL": package.inventory.url}}
    for app, urls in apps.items():
        service = at(services, app)
        configured = {key: at(service, "environment", key) for key in urls}
        found.expect(Rule.APP_SOURCE, at(service, "image") is None and configured == urls, app)


def _check_postgres(found: Findings, services: dict[str, object], database: Database) -> None:
    service = at(services, database.service)
    data = {"type": "volume", "source": database.volume, "target": "/var/lib/postgresql/data"}
    mounted = [{key: at(volume, key) for key in data} for volume in sequence(at(service, "volumes"))]
    found.expect(Rule.POSTGRES_VOLUME, data in mounted, database.service)
    env = at(service, "environment")
    found.expect(
        Rule.POSTGRES_IDENTITY, at(env, "POSTGRES_USER") == at(env, "POSTGRES_DB") == database.name, database.service
    )


def _check_owner_network(
    found: Findings, config: object, store: Database, network: str, consumers: set[str], rule: Rule
) -> None:
    services = mapping(at(config, "services"))
    attached = {name for name, service in services.items() if network in mapping(at(service, "networks"))}
    isolated = keys(at(services, store.service, "networks")) == [network]
    found.expect(
        rule,
        at(config, "networks", network, "internal") is True and attached == {store.service, *consumers} and isolated,
    )


def check_isolation(config: object, project: str, package: Package) -> list[Problem]:
    """The package as rendered for this run touches nothing outside its own project."""
    found = Findings()
    services = mapping(at(config, "services"))
    found.expect(Rule.PROJECT_NAME, at(config, "name") == project)
    found.expect(Rule.SERVICES, keys(services) == list(package.services))
    for name, service in services.items():
        found.expect(
            Rule.PUBLISHED,
            not sequence(at(service, "ports")) and at(service, "network_mode") in (None, "none"),
            name,
        )
    found.expect(Rule.NETWORK_INTERNAL, at(config, "networks", "default", "internal"))
    _check_resources(found, config, project)
    for database in package.databases:
        _check_postgres(found, services, database)
    _check_apps(found, services, package)
    if package.host:
        _check_owner_network(
            found, config, MOUNTED, "filament_database", {"prism3d", "workshop-schema"}, Rule.FILAMENT_NETWORK
        )
        _check_owner_network(found, config, PROJECTS, "projects_database", {"projects"}, Rule.PROJECTS_NETWORK)
        _check_owner_network(
            found, config, PRODUCTION, "production_database", {"prism3d", "workshop-schema"}, Rule.PRODUCTION_NETWORK
        )
    return found.problems


def check_unused(*listings: str) -> list[Problem]:
    """Containers, volumes, networks and images under this project's name must not exist yet."""
    found = Findings()
    found.expect(Rule.REUSED, not "".join(listing.strip() for listing in listings))
    return found.problems


def check_schema(database: Database, answer: str) -> list[Problem]:
    """Require the owner's tables and reject peer tables even when their history is missing."""
    expected = {
        HOST: "t|t|f|f|f|f|f|f|f|f",
        PROJECTS: "f|f|t|t|f|f|f|f|f|f",
        PRODUCTION: "f|t|f|f|f|f|f|f|f|t",
    }.get(database, "f|f|f|f|t|t|t|t|t|f")
    found = Findings()
    found.expect(Rule.SCHEMA, answer.strip() == expected, database.service)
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


def check_refusal(status: int, said: str, subject: str, reason: str) -> list[Problem]:
    """A timeout, a Compose error or another startup failure is not a pass."""
    found = Findings()
    found.expect(Rule.START_ACCEPTED, status == 1 and reason in said, subject)
    return found.problems


def check_migration_dependencies(services: str) -> list[Problem]:
    found = Findings()
    found.expect(
        Rule.MIGRATION_DEPENDENCIES,
        set(services.splitlines()) == {"postgres", "filament-postgres", "production-postgres", "workshop-schema"},
    )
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

    def postgres(self, database: Database, tool: str) -> tuple[str, ...]:
        return ("exec", "-T", database.service, tool, "-U", database.name)

    def psql(self, database: Database, *arguments: str, name: str | None = None, stdin: str | None = None) -> str:
        return self.do(
            *self.postgres(database, "psql"),
            "-XqAt",
            "-v",
            "ON_ERROR_STOP=1",
            "-d",
            name or database.name,
            *arguments,
            stdin=stdin,
        )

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

    def clean_install(self) -> None:
        if self.package.host:
            # The stores mounted by Prism3D must be ready before any app listens.
            self.do("up", "--no-build", "-d", "workshop-schema")
            self.do("wait", "workshop-schema")
            services = self.do("ps", "--all", "--services")
            require(self.package.name, check_migration_dependencies(services))
            self.verify_databases("migration-only startup", (self.package.host, self.package.inventory, PRODUCTION))
        self.up("--no-build")

    def stop_apps(self) -> None:
        stores = {database.service for database in self.package.databases}
        self.do("stop", "-t", "5", *(name for name in self.package.services if name not in stores))

    def empty_database(self, database: Database, keep_as: str) -> None:
        """Keep the previous database intact. The package URL now reaches a new, empty database on this server."""
        rename = f"ALTER DATABASE {database.name} RENAME TO {keep_as}"
        self.psql(database, "-c", rename, "-c", f"CREATE DATABASE {database.name} TEMPLATE template0", name="postgres")

    def history_ddl(self, database: Database) -> str:
        return self.do(*self.postgres(database, "pg_dump"), "-s", "-t", database.history, database.name)

    def seed_baseline(self, database: Database) -> None:
        """Reuse the table definition and just the baseline record from the real SQLx runner.

        Never roll back DDL or erase migrations from a current database.
        """
        history = self.history_ddl(database)
        sql = database.baseline_sql()
        digest = hashlib.sha384(sql).hexdigest()
        applied = (
            f"COPY (SELECT * FROM {database.history} WHERE version = {database.version} AND success\n"
            f"    AND encode(checksum, 'hex') = '{digest}') TO STDOUT"
        )
        row = self.psql(database, "-c", applied)
        if not row:
            raise ToolError(f"{database.service}: {Rule.BASELINE_NOT_APPLIED.value} ({', '.join(database.baseline)})")
        self.empty_database(database, "clean_install")
        self.psql(database, stdin=history)
        self.psql(database, "-1", "-f", "-", stdin=sql.decode())
        self.psql(database, "-c", f"COPY {database.history} FROM STDIN", stdin=row)
        if database == self.package.inventory:
            self.psql(database, stdin=INVENTORY)
        if database == PROJECTS:
            self.psql(database, "-c", f"insert into discover_settings (profile_id) values ('{DISCOVER_PROFILE}')")
        if database == PRODUCTION:
            self.psql(database, stdin=QUEUE_FIXTURE)

    def restore(self, database: Database) -> None:
        dump = self.tmp / f"{database.service}.dump"
        write_from(self.compose(*self.postgres(database, "pg_dump"), "-Fc", database.name), dump, self.env)
        self.empty_database(database, "before_restore")
        restore = self.compose(*self.postgres(database, "pg_restore"), "-d", database.name, "--exit-on-error")
        read_into(restore, dump, self.env)

    def places(self, *options: str) -> str:
        curl = ("exec", "-T", self.package.app, "curl", "-q", "--noproxy", "*", "-sS", "--max-time", "10")
        return self.do(*curl, *options, f"http://proxy:{self.package.port}/api/filament/places")

    def denied(self, *headers: str) -> None:
        write = ("-H", "Content-Type: application/json", "-d", '{"kind":"shelf","name":"Guest write"}')
        status = self.places("-o", "/dev/null", "-w", "%{http_code}", *write, *headers)
        require(self.package.name, check_denied(status))

    def verify_databases(self, stage: str, databases: Sequence[Database]) -> None:
        for database in databases:
            result = self.psql(database, "-c", SCHEMA_QUERY)
            require(f"{self.package.name} after {stage}", check_schema(database, result))

    def verify(self, stage: str) -> None:
        label = f"{self.package.name} after {stage}"
        self.verify_databases(stage, self.package.databases)
        if self.package.host:
            found = Findings()
            profiles = self.psql(PROJECTS, "-c", "select profile_id from discover_settings").splitlines()
            found.expect(Rule.DISCOVER_CHANGED, profiles == ([] if stage == "fresh" else [DISCOVER_PROFILE]))
            queue = self.psql(PRODUCTION, "-c", "select id, copies from plate_requests").splitlines()
            found.expect(Rule.QUEUE_CHANGED, queue == ([] if stage == "fresh" else [f"{QUEUE_REQUEST}|2"]))
            require(label, found.problems)
        self.denied()
        self.denied(*ADMIN)
        stock = json.loads(self.places("-f"))
        if stage == "fresh":
            require(label, check_empty(stock))
        else:
            require(label, check_inventory(stock, self.original))
            self.original = labels(stock)

    def expect_refusal(self, subject: str, reason: str, env: str, service: str, *arguments: str) -> None:
        command = self.compose(
            "run", "--rm", "-T", "--no-deps", "--entrypoint", "timeout", "-e", env, service, "45", *arguments
        )
        result = run(command, cwd=ROOT, env=self.env, capture=True, check=False)
        require(self.package.name, check_refusal(result.returncode, result.stdout + result.stderr, subject, reason))

    def incompatible_baseline(self, database: Database, name: str, sql: bytes, version: int) -> str:
        """Install only the old/foreign baseline in a separate database on this disposable server."""
        self.psql(database, "-c", f"CREATE DATABASE {name} TEMPLATE template0", name="postgres")
        self.psql(database, stdin=self.history_ddl(database), name=name)
        self.psql(database, "-1", "-f", "-", stdin=sql.decode(), name=name)
        digest = hashlib.sha384(sql).hexdigest()
        self.psql(
            database,
            "-c",
            f"INSERT INTO {database.history} (version, description, success, checksum, execution_time) "
            f"VALUES ({version}, 'incompatible baseline', true, decode('{digest}', 'hex'), 0)",
            name=name,
        )
        return f"postgres://{database.name}@{database.service}/{name}"

    def verify_refusals(self) -> None:
        if self.package.host:
            standalone = self.incompatible_baseline(MOUNTED, "standalone", LOCAL.baseline_sql(), 0)
            self.expect_refusal(
                "standalone Filament history",
                "database migration failed: migration",
                f"{FILAMENT_URL}={standalone}",
                "workshop-schema",
                "prism3d",
                "migrate",
            )
            shared = (ROOT / "crates/prism3d/migration-history/0001_workshop.sql").read_bytes()
            legacy = self.incompatible_baseline(self.package.host, "legacy", shared, 1)
            self.expect_refusal(
                "legacy workshop history",
                "the legacy shared workshop database is not supported",
                f"DATABASE_URL={legacy}",
                "workshop-schema",
                "prism3d",
                "migrate",
            )
        else:
            self.expect_refusal(
                "invalid", "FILAMENT_MODE must be", "FILAMENT_MODE=invalid", "filament", "filament-service"
            )
            self.expect_refusal(
                "bundled",
                "bundled Filament is served by prism3d",
                "FILAMENT_MODE=bundled",
                "filament",
                "filament-service",
            )
            mounted = self.incompatible_baseline(LOCAL, "mounted", MOUNTED.baseline_sql(), 0)
            self.expect_refusal(
                "mounted Filament history",
                "database migration failed: migration",
                f"DATABASE_URL={mounted}",
                "filament",
                "filament-service",
            )

    def prepare_images(self, local: Images | None) -> None:
        if local is None:
            # Validate every stage against the same built migrations, including
            # when a developer edits SQL while the disposable check is running.
            self.do("build")
            return
        images = (
            {"prism3d": local.workshop, "workshop-schema": local.workshop, "projects": local.projects}
            if self.package.host
            else {"filament": local.filament}
        )
        for service, image in images.items():
            self.engine("tag", "--", image, f"{self.project}-{service}")

    def exercise(self) -> None:
        package = self.package
        print(f"{package.name}: clean install")
        self.clean_install()
        self.verify("fresh")

        print(f"{package.name}: migrating from the package baselines")
        self.stop_apps()
        for database in package.databases:
            self.seed_baseline(database)
        self.up("--no-build")
        self.verify("upgraded")

        print(f"{package.name}: recreating containers with current images and retained volumes")
        self.up("--no-build", "--force-recreate")
        self.verify("recreated")

        print(f"{package.name}: backup and restore to fresh databases")
        self.stop_apps()
        for database in package.databases:
            self.restore(database)
        self.up("--no-build")
        self.verify("restored")

        print(f"{package.name}: verifying startup refusals")
        self.stop_apps()
        self.verify_refusals()

    def check(self, local: Images | None) -> None:
        print(f"{self.project}: checking isolation")
        self.preflight()
        try:
            self.prepare_images(local)
            self.exercise()
        finally:
            down = run(self.compose("down", "-v", "--rmi", "local", "-t", "5"), cwd=ROOT, env=self.env, check=False)
            if down.returncode != 0 and sys.exc_info()[0] is None:
                raise ToolError(f"{self.package.name}: could not remove {self.project}")


def check(local: Images | None) -> None:
    os.umask(0o077)
    exit_on_signals()
    endpoint = output(["docker", "context", "inspect", "--format", "{{.Endpoints.docker.Host}}"]).strip()
    if not endpoint.startswith("unix://"):
        raise ToolError("Package recovery requires a local Docker socket")
    for package in (WORKSHOP, STANDALONE):
        with tempfile.TemporaryDirectory() as tmp:
            Run(package, endpoint, Path(tmp)).check(local)
    print("Workshop (including Projects and Production) and standalone Filament recovery checks passed")


def main(argv: Sequence[str]) -> int:
    try:
        local = images(argv)
    except ValueError as usage:
        print(usage, file=sys.stderr)
        return 2
    return exit_status(lambda: check(local))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
