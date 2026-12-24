"""Check fresh install, restart and owner-selective restore of the Compose packages.

Exercises new, isolated Compose projects, not a running installation. Use --images only for local
builds of this checkout's prism3d, filament and projects targets.
"""

import base64
import json
import os
import re
import secrets
import shutil
import sqlite3
import sys
import tarfile
import tempfile
from collections.abc import Sequence
from contextlib import closing
from dataclasses import dataclass
from enum import Enum
from pathlib import Path, PurePosixPath
from uuid import UUID

from tools.packaging.checks import (
    Findings,
    Problem,
    at,
    exit_on_signals,
    read_into,
    require,
    sequence,
    write_from,
)
from tools.packaging.owner_schema import (
    HISTORY_QUERY,
    SCHEMA_QUERY,
    SQLITE_HISTORY_QUERY,
    SQLITE_SCHEMA_QUERY,
    check_history,
    check_schema,
)
from tools.packaging.recovery_layout import (
    MACHINES,
    MIXED,
    POSTGRES_STANDALONE,
    POSTGRES_WORKSHOP,
    PRODUCTION,
    PROJECT_STORES,
    PROJECTS,
    SETTINGS_KEY_FILE,
    STANDALONE,
    STORAGE,
    STORAGE_DIR,
    WITHOUT_PROJECTS,
    WITHOUT_WORKFLOW,
    WORKSHOP,
    Database,
    IsolationRule,
    Package,
    check_isolation,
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
  INSERT INTO places (id, kind, name, column_count, row_count)
  VALUES (gen_random_uuid(), 'shelf', 'Recovery shelf', 1, 1)
  RETURNING id
)
INSERT INTO spools (id, place_id, starting_weight_grams, remaining_weight_grams, bought_as)
SELECT gen_random_uuid(), id, 417, 417, 'spool' FROM shelf;
"""
DISCOVER_PROFILE = "2f3ff858-f3d6-41d9-95ad-f843b41c5edb"
QUEUE_REQUEST = "749820b3-c6a2-4860-9385-b0b95725f4ae"
QUEUE_FIXTURE = f"""WITH demand AS (
  INSERT INTO submissions (submitter, grant_revision, submission_key)
  VALUES (gen_random_uuid(), gen_random_uuid(), gen_random_uuid()) RETURNING id
)
INSERT INTO plate_requests (id, submission_id, artifact_id, copies, requirements)
SELECT '{QUEUE_REQUEST}', id, gen_random_uuid(), 2, '{{"format":"gcode"}}' FROM demand;
"""
STORAGE_BINDING = """SELECT location.id, location.marker FROM storage_installation installation
JOIN storage_locations location ON installation.initial_location = location.id WHERE installation.singleton = 1"""


class Rule(Enum):
    REUSED = "refusing to reuse an existing project"
    MIGRATION_DEPENDENCIES = "migration-only startup must start only workshop-schema and the databases it migrates"
    MIGRATION_EXIT = "the one-shot schema container must exit successfully"
    QUEUE_CHANGED = "missing or changed Production queue request"
    WRITE_ALLOWED = "expected a forbidden write"
    INVENTORY_NOT_EMPTY = "expected an empty inventory"
    INVENTORY_CHANGED = "missing or changed inventory"
    LABELS_CHANGED = "inventory labels changed"
    DISCOVER_CHANGED = "Projects did not retain the saved Discover profile"
    START_ACCEPTED = "expected startup to fail for the stated reason"
    RESTORE_SELECTION = "only the selected database may change during restore"
    SHARED_BASELINE = "standalone and bundled Filament must apply the same baseline"
    LOCAL_FILES = "wrong set of persistent SQLite files"
    INSTALLATION_KEYS = "the configured session key and existing settings key must survive recreation"
    STORAGE_LOCATION = "the same default managed Library must remain available with its on-disk marker"
    ROUTE = "unexpected HTTP status for the installed package profile"
    RECREATION = "cold recreation must replace containers and retain the same SQLite files"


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
    expected = {"workshop-schema", *(db.service for db in package.schema_databases if db in package.postgres)}
    found.expect(Rule.MIGRATION_DEPENDENCIES, set(services.splitlines()) == expected)
    return found.problems


def copy_sqlite_files(archive: Path, name: str, destination: Path) -> set[str]:
    """Read the stopped container's database directory, including uncheckpointed WALs."""
    databases = set()
    with tarfile.open(archive) as files:
        for entry in files:
            path = PurePosixPath(entry.name)
            if path.parent != PurePosixPath(name) or not path.name.endswith((".sqlite3", ".sqlite3-wal")):
                continue
            if not entry.isfile():
                raise ToolError(f"expected a regular SQLite file: {entry.name}")
            source = files.extractfile(entry)
            assert source is not None
            with source, (destination / path.name).open("wb") as copy:
                shutil.copyfileobj(source, copy)
            databases.add(path.name.removesuffix("-wal"))
    return databases


def sqlite_owner(directory: Path, db: Database) -> tuple[str, str]:
    path = directory / db.file
    try:
        with closing(sqlite3.connect(f"{path.as_uri()}?mode=ro", uri=True)) as connection:
            schema = "\n".join(row[0] for row in connection.execute(SQLITE_SCHEMA_QUERY))
            history = "\n".join("|".join(map(str, row)) for row in connection.execute(SQLITE_HISTORY_QUERY))
    except sqlite3.Error as error:
        raise ToolError(f"{db.name}: could not read {db.file}: {error}") from error
    return schema, history


@dataclass(frozen=True)
class LocalInstallation:
    """Stable public Library binding and settings key observed after startup."""

    settings_key: str
    location: str | None
    marker: str | None


def default_library(settings: object) -> str | None:
    """The release's existing local managed destination, not a configured network root."""
    locations = sequence(at(settings, "locations"))
    if len(locations) != 1 or at(settings, "can_add_s3") is not False:
        return None
    location = locations[0]
    destination = (at(location, "name"), at(location, "kind"), at(location, "external"))
    if destination != ("Workshop Library", "filesystem", None):
        return None
    if not all(at(location, field) is True for field in ("is_default", "available")):
        return None
    identifier = at(location, "id")
    return identifier if isinstance(identifier, str) else None


def is_uuid(value: str | None) -> bool:
    try:
        return value is not None and UUID(value).int != 0
    except ValueError:
        return False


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

    def migrate_workshop(self) -> None:
        self.do("up", "--no-build", "-d", "workshop-schema")
        # Compose wait may only select running containers. SQLite init can
        # already have exited by then; Docker wait handles either state by ID.
        container = self.do("ps", "--all", "--quiet", "workshop-schema").strip()
        status = self.engine("wait", container).strip() if container else "no schema container"
        require(self.package.name, [] if status == "0" else [Problem(Rule.MIGRATION_EXIT, status)])

    def clean_install(self) -> None:
        if self.package.schema_databases:
            self.migrate_workshop()
            services = self.do("ps", "--all", "--services")
            require(self.package.name, check_migration_dependencies(self.package, services))
            self.verify_postgres("migration-only startup", self.package.schema_databases)
            self.verify_files(
                "migration-only startup", "workshop-schema", self.package.database_dir, self.package.schema_databases
            )
        self.up()
        require(
            self.package.name,
            []
            if set(self.do("ps", "--all", "--services").splitlines()) == self.package.services
            else [Problem(IsolationRule.SERVICES)],
        )

    def stop_apps(self) -> None:
        stores = {db.service for db in self.package.postgres}
        self.do("stop", "-t", "5", *sorted(self.package.services - stores))

    def database_ids(self) -> dict[Database, str]:
        """Database OIDs are independent of the data in a dump."""
        sql = "SELECT oid FROM pg_database WHERE datname = current_database()"
        return {db: self.psql(db, sql).strip() for db in self.package.postgres}

    def restore(self, db: Database) -> None:
        dump = self.tmp / f"{db.service}.dump"
        write_from(self.compose(*self.postgres(db, "pg_dump"), "-Fc", db.name), dump, self.env)
        self.psql(db, f"ALTER DATABASE {db.name} RENAME TO before_restore", name="postgres")
        self.psql(db, f"CREATE DATABASE {db.name} TEMPLATE template0", name="postgres")
        restore = self.compose(*self.postgres(db, "pg_restore"), "-d", db.name, "--exit-on-error")
        read_into(restore, dump, self.env)

    def curl(self, service: str, address: str, *options: str) -> str:
        command = ("exec", "-T", service, "curl", "-q", "--noproxy", "*", "-sS", "--max-time", "10")
        return self.do(*command, *options, f"http://{address}")

    def proxy(self, path: str, *options: str) -> str:
        return self.curl(self.package.app, f"proxy:{self.package.port}{path}", *options)

    def denied(self, *headers: str) -> None:
        write = ("-H", "Content-Type: application/json", "-d", '{"kind":"shelf","name":"Guest write"}')
        status = self.proxy("/api/filament/places", "-o", "/dev/null", "-w", "%{http_code}", *write, *headers)
        require(self.package.name, check_denied(status))

    def verify_routes(self) -> None:
        self.denied()
        self.denied(*ADMIN)
        if not self.package.workshop:
            return
        status = ("-o", "/dev/null", "-w", "%{http_code}")
        production = self.proxy("/api/production/queue", *status, *ADMIN)
        expected = "401" if PRODUCTION in self.package.databases else "404"
        projects = self.proxy("/api/projects/storage/settings", *status, *ADMIN)
        found = Findings()
        found.expect(Rule.ROUTE, production == expected, f"Production HTTP {production}")
        # Caddy authenticates this API before choosing the Projects profile.
        found.expect(Rule.ROUTE, projects == "401", f"Projects HTTP {projects}")
        if PROJECTS not in self.package.databases:
            document = self.curl("prism3d", "127.0.0.1:8080/_prism3d/release/projects", *status)
            found.expect(Rule.ROUTE, document == "404", f"omitted Projects document HTTP {document}")
        require(self.package.name, found.problems)

    def verify_postgres(self, stage: str, databases: Sequence[Database]) -> None:
        for db in databases:
            if db not in self.package.postgres:
                continue
            label = f"{self.package.name} after {stage}"
            require(label, check_schema(db.name, self.psql(db, SCHEMA_QUERY)))
            require(label, check_history(db.name, self.psql(db, HISTORY_QUERY)))

    def verify_files(
        self, stage: str, service: str, directory: PurePosixPath, databases: Sequence[Database]
    ) -> dict[Database, str]:
        label = f"{self.package.name} after {stage}"
        expected = {db.file: db for db in databases if db not in self.package.postgres}
        with tempfile.TemporaryDirectory(dir=self.tmp) as work:
            path = Path(work)
            archive = path / "databases.tar"
            write_from(self.compose("cp", f"{service}:{directory}", "-"), archive, self.env)
            present = copy_sqlite_files(archive, directory.name, path)
            found = Findings()
            found.expect(Rule.LOCAL_FILES, present == expected.keys(), f"{directory}: {sorted(present)}")
            require(label, found.problems)
            histories = {}
            for db in expected.values():
                schema, history = sqlite_owner(path, db)
                require(label, check_schema(db.name, schema))
                require(label, check_history(db.name, history))
                histories[db] = history
            return histories

    def verify_data(self, stage: str, *, fresh: bool = False) -> LocalInstallation:
        label = f"{self.package.name} after {stage}"
        self.verify_postgres(stage, self.package.databases)
        found = Findings()
        if PROJECTS in self.package.postgres:
            profiles = self.psql(PROJECTS, "select profile_id from discover_settings").splitlines()
            found.expect(Rule.DISCOVER_CHANGED, profiles == ([] if fresh else [DISCOVER_PROFILE]))
        if PRODUCTION in self.package.postgres:
            queue = self.psql(PRODUCTION, "select id, copies from plate_requests").splitlines()
            found.expect(Rule.QUEUE_CHANGED, queue == ([] if fresh else [f"{QUEUE_REQUEST}|2"]))
        require(label, found.problems)
        self.verify_routes()
        stock = json.loads(self.proxy("/api/filament/places", "-f"))
        require(label, check_empty(stock) if fresh else check_inventory(stock, self.original))
        self.original = labels(stock)
        return self.installation(label)

    def installation(self, label: str) -> LocalInstallation:
        found = Findings()
        session = self.do("exec", "-T", self.package.app, "printenv", "PRISM3D_SESSION_KEY").strip()
        found.expect(Rule.INSTALLATION_KEYS, session == self.env["PRISM3D_SESSION_KEY"], self.package.app)
        settings = ""
        if self.package.workshop:
            settings = self.do("exec", "-T", "prism3d", "cat", SETTINGS_KEY_FILE).strip()
            found.expect(Rule.INSTALLATION_KEYS, re.fullmatch(r"[0-9a-f]{64}", settings), SETTINGS_KEY_FILE)
        location = None
        marker = None
        if PROJECTS in self.package.databases:
            # The trusted Projects listener sees exactly what a verified admin
            # would see; the public proxy denial is checked separately.
            payload = self.curl("projects", "127.0.0.1:8080/api/projects/storage/settings", "-f", *ADMIN)
            location = default_library(json.loads(payload))
            marker = self.do("exec", "-T", "projects", "cat", str(STORAGE_DIR / "library/.prism3d-storage")).strip()
            found.expect(Rule.STORAGE_LOCATION, is_uuid(location) and is_uuid(marker))
            if STORAGE in self.package.postgres:
                binding = self.psql(STORAGE, STORAGE_BINDING).splitlines()
                found.expect(Rule.STORAGE_LOCATION, binding == [f"{location}|{marker}"], "PostgreSQL binding")
        require(label, found.problems)
        return LocalInstallation(settings, location, marker)

    def seed(self) -> None:
        self.psql(self.package.inventory, INVENTORY)
        if PROJECTS in self.package.postgres:
            self.psql(PROJECTS, f"insert into discover_settings (profile_id) values ('{DISCOVER_PROFILE}')")
        if PRODUCTION in self.package.postgres:
            self.psql(PRODUCTION, QUEUE_FIXTURE)

    def verify_invalid_url(self, service: str, db: Database, *command: str) -> None:
        result = run(
            self.compose(
                "run",
                "--rm",
                "-T",
                "--no-deps",
                "--entrypoint",
                "env",
                service,
                f"{db.key}=not-postgres",
                "timeout",
                "45",
                *command,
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
                f"{service} with invalid {db.name} URL",
                f"{db.key} must be a PostgreSQL connection URL",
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

    def owner_file_histories(self, stage: str) -> dict[Database, str]:
        package = self.package
        app_stores = [db for db in package.databases if db not in PROJECT_STORES]
        histories = self.verify_files(stage, package.app, package.database_dir, app_stores)
        if PROJECTS in package.databases:
            histories.update(self.verify_files(stage, "projects", STORAGE_DIR, PROJECT_STORES))
        return histories

    def sqlite_file_ids(self) -> dict[str, str]:
        """An empty but freshly recreated database is not a persistence proof."""
        ids = {}
        for service in (self.package.app, "projects"):
            directory = STORAGE_DIR if service == "projects" else self.package.database_dir
            paths = [
                str(directory / db.file)
                for db in self.package.databases
                if db not in self.package.postgres and service == self.package.consumers(db)[0]
            ]
            if paths:
                ids[service] = self.do("exec", "-T", service, "stat", "-c", "%i", *paths)
        return ids

    def exercise(self) -> str:
        package = self.package
        print(f"{package.name}: fresh install", flush=True)
        self.clean_install()
        initial = self.verify_data("fresh install", fresh=True)
        if package.postgres == package.databases:
            self.owner_file_histories("Postgres fresh install")
            self.exercise_recovery(initial)
            return self.psql(package.inventory, HISTORY_QUERY).strip()

        files = self.sqlite_file_ids()
        container = self.do("ps", "-q", package.app).strip()
        self.stop_apps()
        histories = self.owner_file_histories("SQLite fresh install")
        if package == WORKSHOP:
            self.verify_invalid_url("workshop-schema", MACHINES, "prism3d", "migrate")
            self.verify_invalid_url("prism3d", MACHINES, "prism3d")
            self.verify_invalid_url("projects", PROJECTS, "project-service")
            self.verify_invalid_url("projects", STORAGE, "project-service")
        if package in (WORKSHOP, STANDALONE, MIXED):
            print(f"{package.name}: cold recreation with retained volumes", flush=True)
            self.up("--force-recreate")
            after = self.verify_data("SQLite recreation", fresh=True)
            current = self.do("ps", "-q", package.app).strip()
            found = Findings()
            found.expect(Rule.RECREATION, container and current and current != container, "application container")
            found.expect(Rule.RECREATION, files == self.sqlite_file_ids(), "SQLite file IDs")
            require(package.name, found.problems)
            self.verify_installation_retained(initial, after)
            self.stop_apps()
            require(
                package.name,
                [] if histories == self.owner_file_histories("SQLite recreation") else [Problem(Rule.RECREATION)],
            )
        return histories[package.inventory]

    def verify_installation_retained(self, before: LocalInstallation, after: LocalInstallation) -> None:
        found = Findings()
        found.expect(Rule.INSTALLATION_KEYS, before.settings_key == after.settings_key)
        found.expect(Rule.STORAGE_LOCATION, (before.location, before.marker) == (after.location, after.marker))
        require(self.package.name, found.problems)

    def exercise_recovery(self, initial: LocalInstallation) -> None:
        self.seed()
        self.verify_data("inserting current-schema fixtures")
        print(f"{self.package.name}: recreating containers with retained volumes", flush=True)
        self.up("--force-recreate")
        self.verify_installation_retained(initial, self.verify_data("recreate"))

        print(f"{self.package.name}: restoring Filament alone into an empty database", flush=True)
        self.stop_apps()
        before = self.database_ids()
        self.restore(self.package.inventory)
        self.up()
        after = self.database_ids()
        changed = {db for db in before if after[db] != before[db]}
        require(self.package.name, [] if changed == {self.package.inventory} else [Problem(Rule.RESTORE_SELECTION)])
        self.verify_installation_retained(initial, self.verify_data("Filament-only restore"))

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
    baselines: dict[bool, str] = {}
    for package in (
        WORKSHOP,
        STANDALONE,
        WITHOUT_WORKFLOW,
        WITHOUT_PROJECTS,
        POSTGRES_WORKSHOP,
        POSTGRES_STANDALONE,
        MIXED,
    ):
        with tempfile.TemporaryDirectory() as tmp:
            history = Run(package, endpoint, Path(tmp)).check(local)
            postgres = package.inventory in package.postgres
            baseline = baselines.setdefault(postgres, history)
            require(package.name, [] if baseline == history else [Problem(Rule.SHARED_BASELINE)])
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
