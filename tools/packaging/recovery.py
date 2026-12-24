"""Check fresh install, restart and owner-selective restore of the Compose packages.

Exercises new, isolated Compose projects, not a running installation. Use --images only for local
builds of this checkout's prism3d, filament and projects targets.
"""

import base64
import json
import os
import secrets
import sys
import tempfile
from collections.abc import Sequence
from dataclasses import dataclass, replace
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
from tools.packaging.owner_schema import HISTORY_QUERY, SCHEMA_QUERY, check_history, check_schema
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
  INSERT INTO places (id, kind, name, column_count, row_count)
  VALUES (gen_random_uuid(), 'shelf', 'Recovery shelf', 1, 1)
  RETURNING id
)
INSERT INTO spools (id, place_id, starting_weight_grams, remaining_weight_grams, bought_as)
SELECT gen_random_uuid(), id, 417, 417, 'spool' FROM shelf;
"""
HOST_URL = "DATABASE_URL"
MACHINES_URL = "PRISM3D_MACHINES_DATABASE_URL"
FILAMENT_URL = "PRISM3D_FILAMENT_DATABASE_URL"
PRODUCTION_URL = "PRISM3D_PRODUCTION_DATABASE_URL"
DISCOVER_PROFILE = "2f3ff858-f3d6-41d9-95ad-f843b41c5edb"
QUEUE_REQUEST = "749820b3-c6a2-4860-9385-b0b95725f4ae"
QUEUE_FIXTURE = f"""WITH demand AS (
  INSERT INTO submissions (submitter, grant_revision, submission_key)
  VALUES (gen_random_uuid(), gen_random_uuid(), gen_random_uuid()) RETURNING id
)
INSERT INTO plate_requests (id, submission_id, artifact_id, copies, requirements)
SELECT '{QUEUE_REQUEST}', id, gen_random_uuid(), 2, '{{"format":"gcode"}}' FROM demand;
"""


@dataclass(frozen=True)
class Database:
    """One owner store in a Compose deployment."""

    service: str
    name: str
    volume: str
    network: str
    key: str

    @property
    def url(self) -> str:
        return f"postgres://{self.name}@{self.service}/{self.name}"


HOST = Database("postgres", "prism3d", "postgres_data", "database", HOST_URL)
MACHINES = Database("machines-postgres", "machines", "machines_data", "machines_database", MACHINES_URL)
MOUNTED = Database("filament-postgres", "filament", "filament_data", "filament_database", FILAMENT_URL)
LOCAL = Database("postgres", "filament", "postgres_data", "database", FILAMENT_URL)
LOCAL_HOST = Database("host-postgres", "prism3d", "host_data", "host_database", HOST_URL)
PROJECTS = Database("projects-postgres", "projects", "projects_data", "projects_database", HOST_URL)
PRODUCTION = Database("production-postgres", "production", "production_data", "production_database", PRODUCTION_URL)


@dataclass(frozen=True)
class Package:
    """A Compose package and its installed data owners."""

    name: str
    files: tuple[str, ...]
    databases: tuple[Database, ...]
    app: str
    port: int

    @property
    def schema_databases(self) -> tuple[Database, ...]:
        return tuple(db for db in self.databases if db != PROJECTS) if self.app == "prism3d" else ()

    @property
    def services(self) -> set[str]:
        names = {self.app, "proxy", *(db.service for db in self.databases)}
        if self.schema_databases:
            names.add("workshop-schema")
        if PROJECTS in self.databases:
            names.add("projects")
        return names

    def consumers(self, db: Database) -> tuple[str, ...]:
        if db == PROJECTS:
            return ("projects",)
        if self.schema_databases:
            return (self.app, "workshop-schema")
        return (self.app,)

    @property
    def inventory(self) -> Database:
        return next(db for db in self.databases if db.key == FILAMENT_URL)


WORKSHOP = Package(
    "workshop",
    ("compose.yaml", "deploy/compose/no-searxng.yaml"),
    (HOST, MACHINES, MOUNTED, PROJECTS, PRODUCTION),
    "prism3d",
    8080,
)
STANDALONE = Package("standalone", ("compose.filament.yaml",), (LOCAL_HOST, LOCAL), "filament", 8081)
WITHOUT_WORKFLOW = replace(
    WORKSHOP,
    name="without-workflow",
    files=(*WORKSHOP.files, "deploy/compose/no-workflow.yaml"),
    databases=tuple(db for db in WORKSHOP.databases if db != PRODUCTION),
)
WITHOUT_PROJECTS = replace(
    WITHOUT_WORKFLOW,
    name="without-projects",
    files=("compose.yaml", "deploy/compose/no-projects.yaml"),
    databases=tuple(db for db in WITHOUT_WORKFLOW.databases if db != PROJECTS),
)


class Rule(Enum):
    PROJECT_NAME = "the project must have the disposable name"
    SERVICES = "unexpected set of services"
    PUBLISHED = "no service may publish a port or join a network outside this project"
    NETWORK_INTERNAL = "the default network must be internal"
    SHARED_RESOURCE = "every network and volume must belong to this project"
    POSTGRES_VOLUME = "Postgres must keep its data in its own volume"
    POSTGRES_IDENTITY = "Postgres must have the expected database and role"
    OWNER_NETWORK = "only the owner and its Postgres may join the private database network"
    APP_SOURCE = "the app must be built from this checkout and use the package's database URL"
    REUSED = "refusing to reuse an existing project"
    MIGRATION_DEPENDENCIES = "migration-only startup must start only workshop-schema and the databases it migrates"
    QUEUE_CHANGED = "missing or changed Production queue request"
    WRITE_ALLOWED = "expected a forbidden write"
    INVENTORY_NOT_EMPTY = "expected an empty inventory"
    INVENTORY_CHANGED = "missing or changed inventory"
    LABELS_CHANGED = "inventory labels changed"
    DISCOVER_CHANGED = "Projects did not retain the saved Discover profile"
    START_ACCEPTED = "expected startup to fail for the stated reason"
    RESTORE_SELECTION = "only the selected database may change during restore"
    SHARED_BASELINE = "standalone and bundled Filament must apply the same baseline"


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
    """Each app is built from this checkout and uses the package's own databases."""
    apps: dict[str, dict[str, str]] = {}
    for database in package.databases:
        for app in package.consumers(database):
            apps.setdefault(app, {})[database.key] = database.url
    for app, urls in apps.items():
        service = at(services, app)
        configured = {key: at(service, "environment", key) for key in urls}
        found.expect(Rule.APP_SOURCE, at(service, "image") is None and configured == urls, app)


def _check_postgres(found: Findings, config: object, database: Database, consumers: tuple[str, ...]) -> None:
    services = mapping(at(config, "services"))
    service = at(services, database.service)
    data = {"type": "volume", "source": database.volume, "target": "/var/lib/postgresql/data"}
    mounted = [{key: at(volume, key) for key in data} for volume in sequence(at(service, "volumes"))]
    found.expect(Rule.POSTGRES_VOLUME, data in mounted, database.service)
    env = at(service, "environment")
    found.expect(
        Rule.POSTGRES_IDENTITY, at(env, "POSTGRES_USER") == at(env, "POSTGRES_DB") == database.name, database.service
    )
    network = database.network
    attached = {name for name, spec in services.items() if network in mapping(at(spec, "networks"))}
    private = at(config, "networks", network, "internal") is True
    found.expect(
        Rule.OWNER_NETWORK,
        private and keys(at(service, "networks")) == [network] and attached == {database.service, *consumers},
        database.service,
    )


def check_isolation(config: object, project: str, package: Package) -> list[Problem]:
    """The package as rendered for this run touches nothing outside its own project."""
    found = Findings()
    services = mapping(at(config, "services"))
    found.expect(Rule.PROJECT_NAME, at(config, "name") == project)
    found.expect(Rule.SERVICES, set(services) == package.services)
    for name, service in services.items():
        found.expect(
            Rule.PUBLISHED,
            not sequence(at(service, "ports")) and at(service, "network_mode") in (None, "none"),
            name,
        )
    found.expect(Rule.NETWORK_INTERNAL, at(config, "networks", "default", "internal"))
    _check_resources(found, config, project)
    for database in package.databases:
        _check_postgres(found, config, database, package.consumers(database))
    _check_apps(found, services, package)
    return found.problems


def check_unused(*listings: str) -> list[Problem]:
    """Containers, volumes, networks and images under this project's name must not exist yet."""
    found = Findings()
    found.expect(Rule.REUSED, not "".join(listing.strip() for listing in listings))
    return found.problems


def check_denied(status: str) -> list[Problem]:
    found = Findings()
    found.expect(Rule.WRITE_ALLOWED, status.strip() == "403", f"HTTP {status.strip()}")
    return found.problems


def check_empty(stock: object) -> list[Problem]:
    found = Findings()
    found.expect(Rule.INVENTORY_NOT_EMPTY, at(stock, "places") == [] and at(stock, "not_placed") == [])
    return found.problems


def labels(stock: object) -> tuple[str, str] | None:
    """The label codes of the seeded shelf and spool, or None if the record has changed."""
    places = sequence(at(stock, "places"))
    spools = sequence(at(places, 0, "spools"))
    if len(places) != 1 or at(places, 0, "name") != "Recovery shelf" or len(spools) != 1:
        return None
    if (at(spools, 0, "starting_grams"), at(spools, 0, "remaining_grams")) != (417, 417):
        return None
    place, spool = at(places, 0, "code"), at(spools, 0, "code")
    if isinstance(place, str) and isinstance(spool, str) and (len(place), len(spool)) == (3, 5):
        return place, spool
    return None


def check_inventory(stock: object, original: tuple[str, str] | None) -> list[Problem]:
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


def check_migration_dependencies(package: Package, services: str) -> list[Problem]:
    found = Findings()
    expected = {"workshop-schema", *(db.service for db in package.schema_databases)}
    found.expect(Rule.MIGRATION_DEPENDENCIES, set(services.splitlines()) == expected)
    return found.problems


class Run:
    """One package in its own disposable Compose project."""

    def __init__(self, package: Package, endpoint: str, tmp: Path) -> None:
        self.package = package
        self.project = f"prism3d-check-{package.name}-{secrets.token_hex(12)}"
        self.tmp = tmp
        self.original: tuple[str, str] | None = None
        session = base64.b64encode(secrets.token_bytes(32)).decode()
        # Use the local engine, not ambient Compose profiles, providers, keys or URLs.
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

    def postgres(self, db: Database, tool: str) -> tuple[str, ...]:
        return ("exec", "-T", db.service, tool, "-U", db.name)

    def psql(self, db: Database, sql: str, *, name: str | None = None) -> str:
        return self.do(*self.postgres(db, "psql"), "-XqAt", "-v", "ON_ERROR_STOP=1", "-d", name or db.name, "-c", sql)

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
        self.do("up", "--no-build", *options, "-d", "--wait", "--wait-timeout", "120")

    def clean_install(self) -> None:
        if self.package.schema_databases:
            self.do("up", "--no-build", "-d", "workshop-schema")
            self.do("wait", "workshop-schema")
            services = self.do("ps", "--all", "--services")
            require(self.package.name, check_migration_dependencies(self.package, services))
            self.verify_databases("migration-only startup", self.package.schema_databases)
        self.up()
        require(
            self.package.name,
            []
            if set(self.do("ps", "--all", "--services").splitlines()) == self.package.services
            else [Problem(Rule.SERVICES)],
        )

    def stop_apps(self) -> None:
        stores = {db.service for db in self.package.databases}
        self.do("stop", "-t", "5", *sorted(self.package.services - stores))

    def database_ids(self) -> dict[Database, str]:
        """Database OIDs are independent of the data in a dump."""
        sql = "SELECT oid FROM pg_database WHERE datname = current_database()"
        return {db: self.psql(db, sql).strip() for db in self.package.databases}

    def restore(self, db: Database) -> None:
        dump = self.tmp / f"{db.service}.dump"
        write_from(self.compose(*self.postgres(db, "pg_dump"), "-Fc", db.name), dump, self.env)
        self.psql(db, f"ALTER DATABASE {db.name} RENAME TO before_restore", name="postgres")
        self.psql(db, f"CREATE DATABASE {db.name} TEMPLATE template0", name="postgres")
        restore = self.compose(*self.postgres(db, "pg_restore"), "-d", db.name, "--exit-on-error")
        read_into(restore, dump, self.env)

    def places(self, *options: str) -> str:
        curl = ("exec", "-T", self.package.app, "curl", "-q", "--noproxy", "*", "-sS", "--max-time", "10")
        return self.do(*curl, *options, f"http://proxy:{self.package.port}/api/filament/places")

    def denied(self, *headers: str) -> None:
        write = ("-H", "Content-Type: application/json", "-d", '{"kind":"shelf","name":"Guest write"}')
        status = self.places("-o", "/dev/null", "-w", "%{http_code}", *write, *headers)
        require(self.package.name, check_denied(status))

    def verify_databases(self, stage: str, databases: Sequence[Database]) -> None:
        for db in databases:
            label = f"{self.package.name} after {stage}"
            require(label, check_schema(db.name, self.psql(db, SCHEMA_QUERY)))
            require(label, check_history(db.name, self.psql(db, HISTORY_QUERY)))

    def verify_data(self, stage: str, *, fresh: bool = False) -> None:
        label = f"{self.package.name} after {stage}"
        self.verify_databases(stage, self.package.databases)
        found = Findings()
        if PROJECTS in self.package.databases:
            profiles = self.psql(PROJECTS, "select profile_id from discover_settings").splitlines()
            found.expect(Rule.DISCOVER_CHANGED, profiles == ([] if fresh else [DISCOVER_PROFILE]))
        if PRODUCTION in self.package.databases:
            queue = self.psql(PRODUCTION, "select id, copies from plate_requests").splitlines()
            found.expect(Rule.QUEUE_CHANGED, queue == ([] if fresh else [f"{QUEUE_REQUEST}|2"]))
        require(label, found.problems)
        self.denied()
        self.denied(*ADMIN)
        stock = json.loads(self.places("-f"))
        require(label, check_empty(stock) if fresh else check_inventory(stock, self.original))
        self.original = labels(stock)

    def seed(self) -> None:
        self.psql(self.package.inventory, INVENTORY)
        if PROJECTS in self.package.databases:
            self.psql(PROJECTS, f"insert into discover_settings (profile_id) values ('{DISCOVER_PROFILE}')")
        if PRODUCTION in self.package.databases:
            self.psql(PRODUCTION, QUEUE_FIXTURE)

    def verify_missing_url(self, url: str, service: str, *command: str) -> None:
        compose = self.compose(
            "run", "--rm", "-T", "--no-deps", "--entrypoint", "env", service, "-u", url, "timeout", "45", *command
        )
        result = run(compose, cwd=ROOT, env=self.env, capture=True, check=False)
        subject = f"{service} without {url}"
        require(self.package.name, check_refusal(result.returncode, result.stdout + result.stderr, subject, url))

    def verify_required_urls(self) -> None:
        if self.package.schema_databases:
            for db in self.package.schema_databases:
                # An empty Filament URL is how the reduced Printers fixture omits Filament.
                if db != MOUNTED:
                    self.verify_missing_url(db.key, "workshop-schema", "prism3d", "migrate")
        else:
            for db in self.package.databases:
                self.verify_missing_url(db.key, "filament", "filament-service")
        if PROJECTS in self.package.databases:
            self.verify_projects_opt_in()

    def verify_projects_opt_in(self) -> None:
        # An absent URL selects SQLite. A present invalid URL must fail, not
        # create a local owner database in place of the configured PostgreSQL.
        result = run(
            self.compose(
                "run",
                "--rm",
                "-T",
                "--no-deps",
                "--entrypoint",
                "env",
                "projects",
                "DATABASE_URL=not-postgres",
                "timeout",
                "45",
                "project-service",
            ),
            cwd=ROOT,
            env=self.env,
            capture=True,
            check=False,
        )
        require(
            self.package.name,
            check_refusal(
                result.returncode,
                result.stdout + result.stderr,
                "Projects PostgreSQL opt-in",
                "DATABASE_URL must be a PostgreSQL connection URL",
            ),
        )

    def prepare_images(self, local: Images | None) -> None:
        if local is None:
            self.do("build")
            return
        sources = {
            "prism3d": local.workshop,
            "workshop-schema": local.workshop,
            "projects": local.projects,
            "filament": local.filament,
        }
        for service in sorted(self.package.services & sources.keys()):
            self.engine("tag", "--", sources[service], f"{self.project}-{service}")

    def exercise(self) -> str:
        package = self.package
        print(f"{package.name}: fresh install", flush=True)
        self.clean_install()
        self.verify_data("fresh install", fresh=True)
        if package in (WORKSHOP, STANDALONE):
            self.exercise_recovery()
        return self.psql(package.inventory, HISTORY_QUERY)

    def exercise_recovery(self) -> None:
        self.verify_required_urls()
        self.seed()
        self.verify_data("inserting current-schema fixtures")
        print(f"{self.package.name}: recreating containers with retained volumes", flush=True)
        self.up("--force-recreate")
        self.verify_data("recreate")

        print(f"{self.package.name}: restoring Filament alone into an empty database", flush=True)
        self.stop_apps()
        before = self.database_ids()
        self.restore(self.package.inventory)
        self.up()
        after = self.database_ids()
        changed = {db for db in before if after[db] != before[db]}
        require(self.package.name, [] if changed == {self.package.inventory} else [Problem(Rule.RESTORE_SELECTION)])
        self.verify_data("Filament-only restore")

    def check(self, local: Images | None) -> str:
        print(f"{self.project}: checking isolation", flush=True)
        self.preflight()
        try:
            self.prepare_images(local)
            return self.exercise()
        except ToolError:
            run(self.compose("ps", "--all"), cwd=ROOT, env=self.env, check=False)
            run(self.compose("logs", "--tail", "40"), cwd=ROOT, env=self.env, check=False)
            raise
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
    baseline: str | None = None
    for package in (WORKSHOP, STANDALONE, WITHOUT_WORKFLOW, WITHOUT_PROJECTS):
        with tempfile.TemporaryDirectory() as tmp:
            history = Run(package, endpoint, Path(tmp)).check(local)
            require(package.name, [] if baseline in (None, history) else [Problem(Rule.SHARED_BASELINE)])
            baseline = history
    print("Workshop profiles and standalone Filament fresh install and recovery checks passed")


def main(argv: Sequence[str]) -> int:
    try:
        local = images(argv)
    except ValueError as usage:
        print(usage, file=sys.stderr)
        return 2
    return exit_status(lambda: check(local))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
