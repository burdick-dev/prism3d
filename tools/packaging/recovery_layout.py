"""Expected Compose layouts for the disposable package runtime check."""

from dataclasses import dataclass, replace
from enum import Enum
from pathlib import PurePosixPath

from tools.packaging.checks import Findings, Problem, at, keys, mapping, sequence
from tools.process import ROOT

HOST_URL = "DATABASE_URL"
MACHINES_URL = "PRISM3D_MACHINES_DATABASE_URL"
FILAMENT_URL = "PRISM3D_FILAMENT_DATABASE_URL"
PRODUCTION_URL = "PRISM3D_PRODUCTION_DATABASE_URL"
STORAGE_URL = "PRISM3D_STORAGE_DATABASE_URL"
URL_KEYS = (HOST_URL, MACHINES_URL, FILAMENT_URL, PRODUCTION_URL, STORAGE_URL)


@dataclass(frozen=True)
class Database:
    """A data owner and its local file and opt-in PostgreSQL identities."""

    service: str
    name: str
    volume: str
    network: str
    key: str
    file: str

    @property
    def url(self) -> str:
        return f"postgres://{self.name}@{self.service}/{self.name}"


HOST = Database("postgres", "prism3d", "postgres_data", "database", HOST_URL, "host.sqlite3")
MACHINES = Database(
    "machines-postgres", "machines", "machines_data", "machines_database", MACHINES_URL, "machines.sqlite3"
)
MOUNTED = Database(
    "filament-postgres", "filament", "filament_data", "filament_database", FILAMENT_URL, "filament.sqlite3"
)
LOCAL = Database("postgres", "filament", "postgres_data", "database", FILAMENT_URL, "filament.sqlite3")
LOCAL_HOST = Database("host-postgres", "prism3d", "host_data", "host_database", HOST_URL, "host.sqlite3")
PROJECTS = Database("projects-postgres", "projects", "projects_data", "projects_database", HOST_URL, "projects.sqlite3")
STORAGE = Database("storage-postgres", "storage", "storage_data", "storage_database", STORAGE_URL, "catalog.sqlite3")
PRODUCTION = Database(
    "production-postgres", "production", "production_data", "production_database", PRODUCTION_URL, "production.sqlite3"
)
PROJECT_STORES = (PROJECTS, STORAGE)
STORAGE_DIR = PurePosixPath("/var/lib/project-storage")
STORAGE_VOLUME = "projects_storage"
SETTINGS_KEY_FILE = "/var/lib/prism3d/settings/key"


@dataclass(frozen=True)
class Package:
    """The installed owners and the subset explicitly opting in to PostgreSQL."""

    name: str
    files: tuple[str, ...]
    databases: tuple[Database, ...]
    app: str
    port: int
    postgres: tuple[Database, ...] = ()

    @property
    def workshop(self) -> bool:
        return self.app == "prism3d"

    @property
    def schema_databases(self) -> tuple[Database, ...]:
        return tuple(db for db in self.databases if db not in PROJECT_STORES) if self.workshop else ()

    @property
    def services(self) -> set[str]:
        names = {self.app, "proxy", *(db.service for db in self.postgres)}
        if self.workshop:
            names.add("workshop-schema")
        if PROJECTS in self.databases:
            names.add("projects")
        return names

    def consumers(self, db: Database) -> tuple[str, ...]:
        if db in PROJECT_STORES:
            return ("projects",)
        return (self.app, "workshop-schema") if self.workshop else (self.app,)

    @property
    def inventory(self) -> Database:
        return MOUNTED if self.workshop else LOCAL

    @property
    def database_dir(self) -> PurePosixPath:
        return PurePosixPath(f"/var/lib/{self.app}/database")

    @property
    def database_volume(self) -> str:
        return f"{self.app}_database"


WORKSHOP = Package(
    "workshop",
    ("compose.yaml", "deploy/compose/no-searxng.yaml"),
    (HOST, MACHINES, MOUNTED, PROJECTS, STORAGE, PRODUCTION),
    "prism3d",
    8080,
)
STANDALONE = Package("standalone", ("compose.filament.yaml",), (LOCAL_HOST, LOCAL), "filament", 8081)
WITHOUT_WORKFLOW = replace(
    WORKSHOP,
    name="without-workflow",
    files=(*WORKSHOP.files, "deploy/compose/no-workflow.yaml"),
    databases=(HOST, MACHINES, MOUNTED, PROJECTS, STORAGE),
)
WITHOUT_PROJECTS = replace(
    WITHOUT_WORKFLOW,
    name="without-projects",
    files=("compose.yaml", "deploy/compose/no-projects.yaml"),
    databases=(HOST, MACHINES, MOUNTED),
)
POSTGRES_WORKSHOP = replace(
    WORKSHOP,
    name="postgres-workshop",
    files=(*WORKSHOP.files, "deploy/compose/postgres.yaml"),
    postgres=WORKSHOP.databases,
)
POSTGRES_STANDALONE = replace(
    STANDALONE,
    name="postgres-standalone",
    files=(*STANDALONE.files, "deploy/compose/filament.postgres.yaml"),
    postgres=STANDALONE.databases,
)
MIXED = replace(
    WORKSHOP,
    name="mixed-storage",
    files=(*WORKSHOP.files, "e2e/mixed-postgres.yaml"),
    postgres=(STORAGE,),
)


class IsolationRule(Enum):
    PROJECT_NAME = "the project must have the disposable name"
    SERVICES = "unexpected set of services"
    PUBLISHED = "no service may publish a port or join a network outside this project"
    SHARED_RESOURCE = "every network and volume must belong to this project"
    NETWORK_INTERNAL = "every network in the disposable run must be internal"
    POSTGRES_VOLUME = "Postgres must keep its data in its own volume"
    POSTGRES_IDENTITY = "Postgres must have the expected database and role"
    OWNER_NETWORK = "only the owner and its Postgres may join the private database network"
    APP_SOURCE = "the app must be built from this checkout and only use selected database URLs"
    LOCAL_DISK = "the package must use its private local data volume"
    PROFILE = "the released app and proxy must agree on the installed owners"


def _check_resources(found: Findings, config: object, project: str) -> None:
    for kind in ("networks", "volumes"):
        for name, resource in mapping(at(config, kind)).items():
            private = not at(resource, "external") and at(resource, "name") == f"{project}_{name}"
            found.expect(IsolationRule.SHARED_RESOURCE, private, name)
    for name, spec in mapping(at(config, "networks")).items():
        found.expect(IsolationRule.NETWORK_INTERNAL, at(spec, "internal") is True, name)
    found.expect(IsolationRule.NETWORK_INTERNAL, "default" in mapping(at(config, "networks")), "default")


def _database_urls(service: object, *, omits_production: bool) -> dict[str, object]:
    env = mapping(at(service, "environment"))
    # The shipped omission overlay clears an inherited Production URL. Other
    # owners require an absent URL rather than an explicitly empty value.
    urls = {key: env[key] for key in URL_KEYS if key in env}
    if omits_production and urls.get(PRODUCTION_URL) == "":
        del urls[PRODUCTION_URL]
    return urls


def _check_apps(found: Findings, services: dict[str, object], package: Package) -> None:
    targets = {"workshop-schema": "prism3d", "prism3d": "prism3d", "filament": "filament", "projects": "projects"}
    for app in sorted(package.services & targets.keys()):
        expected = {db.key: db.url for db in package.postgres if app in package.consumers(db)}
        service = at(services, app)
        omits_production = app in ("prism3d", "workshop-schema") and PRODUCTION not in package.databases
        urls = _database_urls(service, omits_production=omits_production)
        source = (at(service, "image"), at(service, "build", "context"), at(service, "build", "target"))
        found.expect(IsolationRule.APP_SOURCE, source == (None, str(ROOT), targets[app]) and urls == expected, app)


def _local_volume(config: object, service: str, source: str, path: str) -> bool:
    spec = at(config, "volumes", source)
    mounts = sequence(at(config, "services", service, "volumes"))
    mount = next((m for m in mounts if at(m, "target") == path), None)
    return (
        spec is not None
        and at(spec, "driver") in (None, "local")
        and not at(spec, "driver_opts")
        and at(mount, "type") == "volume"
        and at(mount, "source") == source
        and not at(mount, "read_only")
    )


def _check_local_disks(found: Findings, config: object, package: Package) -> None:
    for service in package.consumers(package.inventory):
        local = _local_volume(config, service, package.database_volume, str(package.database_dir))
        found.expect(IsolationRule.LOCAL_DISK, local, service)
    if not package.workshop:
        return
    settings = str(PurePosixPath(SETTINGS_KEY_FILE).parent)
    found.expect(IsolationRule.LOCAL_DISK, _local_volume(config, "prism3d", "prism3d_settings", settings), settings)
    projects = (
        _local_volume(config, "projects", STORAGE_VOLUME, str(STORAGE_DIR))
        and at(config, "services", "projects", "environment", "PROJECT_STORAGE_DATA_DIR") == str(STORAGE_DIR)
        if PROJECTS in package.databases
        else at(config, "volumes", STORAGE_VOLUME) is None
    )
    found.expect(IsolationRule.LOCAL_DISK, projects, str(STORAGE_DIR))


def _check_postgres(found: Findings, config: object, database: Database, consumers: tuple[str, ...]) -> None:
    services = mapping(at(config, "services"))
    service = at(services, database.service)
    data = _local_volume(config, database.service, database.volume, "/var/lib/postgresql/data")
    found.expect(IsolationRule.POSTGRES_VOLUME, data, database.service)
    env = at(service, "environment")
    found.expect(
        IsolationRule.POSTGRES_IDENTITY,
        at(env, "POSTGRES_USER") == at(env, "POSTGRES_DB") == database.name,
        database.service,
    )
    network = database.network
    attached = {name for name, spec in services.items() if network in mapping(at(spec, "networks"))}
    found.expect(
        IsolationRule.OWNER_NETWORK,
        keys(at(service, "networks")) == [network] and attached == {database.service, *consumers},
        database.service,
    )


def _check_profiles(found: Findings, services: dict[str, object], package: Package) -> None:
    if not package.workshop:
        return
    if PROJECTS not in package.databases:
        for service in ("prism3d", "proxy"):
            omitted = at(services, service, "environment", "PROJECTS_PROFILE") == "without_projects"
            found.expect(IsolationRule.PROFILE, omitted, service)
    if PRODUCTION not in package.databases:
        for service in ("prism3d", "workshop-schema", "proxy"):
            omitted = at(services, service, "environment", "WORKFLOW_PROFILE") == "without_workflow"
            found.expect(IsolationRule.PROFILE, omitted, service)


def check_isolation(config: object, project: str, package: Package) -> list[Problem]:
    """The rendered package touches nothing outside the new disposable project."""
    found = Findings()
    services = mapping(at(config, "services"))
    found.expect(IsolationRule.PROJECT_NAME, at(config, "name") == project)
    found.expect(IsolationRule.SERVICES, set(services) == package.services)
    for name, service in services.items():
        found.expect(
            IsolationRule.PUBLISHED,
            not sequence(at(service, "ports")) and at(service, "network_mode") in (None, "none"),
            name,
        )
    _check_resources(found, config, project)
    for database in package.postgres:
        _check_postgres(found, config, database, package.consumers(database))
    _check_apps(found, services, package)
    _check_local_disks(found, config, package)
    _check_profiles(found, services, package)
    return found.problems
