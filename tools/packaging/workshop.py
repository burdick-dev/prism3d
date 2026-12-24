"""Check the workshop's Compose and Helm packaging contract. Validates Caddy in a throwaway container.

No Kubernetes context or running workshop is needed, and none is contacted.
"""

import base64
import json
import secrets
import sys
from collections.abc import Mapping, Sequence
from enum import Enum

from tools.packaging.checks import (
    CHARTS,
    Findings,
    Problem,
    accepted,
    at,
    by_kind,
    compose_config,
    environment,
    field,
    helm_refuses,
    helm_template,
    index,
    keys,
    mapping,
    require,
    sequence,
    succeeds,
)
from tools.packaging.sqlite_claim import DATABASE_SECURITY, claim_mounts, private_directory, retained_claim
from tools.process import ROOT, ToolError, exit_status, output, run

PUBLIC_URL = "https://workshop.example.org"
OTLP_HOST = "collector.example.org:4318"
DATABASE_URL = "postgres://db.example.org/prism3d"
MACHINES_DATABASE = "PRISM3D_MACHINES_DATABASE_URL"
MACHINES_DATABASE_URL = "postgres://machines-db.example.org/machines"
FILAMENT_DATABASE_URL = "postgres://filament-db.example.org/filament"
FILAMENT_DATABASE = "PRISM3D_FILAMENT_DATABASE_URL"
PRODUCTION_DATABASE = "PRISM3D_PRODUCTION_DATABASE_URL"
PRODUCTION_DATABASE_URL = "postgres://production-db.example.org/production"
HOST_HISTORY = "PRISM3D_HOST_GRANT_HISTORY"
SANDBOX_PRODUCTION_URL = "postgres://production@production-postgres/production"
SANDBOX_HOST_HISTORY = "805d3506-d941-42e7-9d10-472bf1fd9f44"
EXTERNAL_HOST_HISTORY = "50538d0c-6696-4b3a-865d-85e5d93a5208"
PRODUCTION_POSTGRES = "production-postgres"
PROJECTS_DATABASE_URL = "postgres://projects-db.example.org/projects"
PROJECTS_DATABASE = "PRISM3D_PROJECTS_DATABASE_URL"
STORAGE_DATABASE = "PRISM3D_STORAGE_DATABASE_URL"
STORAGE_DATABASE_URL = "postgres://storage-db.example.org/storage"
SOCKET_ENV = "PRISM3D_FILAMENT_PROXY_SOCKET"
SESSION_KEY = "PRISM3D_SESSION_KEY"
SETTINGS_KEY_FILE = "PRISM3D_SETTINGS_KEY_FILE"
SANDBOX_DATABASES = {
    "DATABASE_URL": "postgres://prism3d@postgres/prism3d",
    MACHINES_DATABASE: "postgres://machines@machines-postgres/machines",
    FILAMENT_DATABASE: "postgres://filament@filament-postgres/filament",
}
DATABASE_DIR = "/var/lib/prism3d/database"
DATABASE_VOLUME = "prism3d_database"
SQLITE_PATHS = {
    f"PRISM3D_{owner.upper()}_SQLITE_PATH": f"{DATABASE_DIR}/{owner}.sqlite3"
    for owner in ("host", "machines", "filament", "production")
}
SOCKET_DIR = "/run/prism3d/ingress"
SOCKET = f"{SOCKET_DIR}/workshop.sock"
CADDY_HOME = {"XDG_CONFIG_HOME": "/tmp", "XDG_DATA_HOME": "/tmp"}
INGRESS_OWNER = "10001:10001"
LEGACY_FILAMENT_ENV = {"FILAMENT_BIND", "FILAMENT_MODE", "FILAMENT_UPSTREAM"}
PRIVATE_ENV = {
    MACHINES_DATABASE,
    FILAMENT_DATABASE,
    PROJECTS_DATABASE,
    PRODUCTION_DATABASE,
    HOST_HISTORY,
    SOCKET_ENV,
    SESSION_KEY,
    SETTINGS_KEY_FILE,
}
SANDBOX_POSTGRES = {
    "postgres": ("database", "postgres_data", "prism3d"),
    "machines-postgres": ("machines_database", "machines_data", "machines"),
    "filament-postgres": ("filament_database", "filament_data", "filament"),
    PRODUCTION_POSTGRES: ("production_database", "production_data", "production"),
}
CORE_SERVICES = {"prism3d", "proxy", "workshop-schema"}
PROJECTS_SERVICES = {"projects", "searxng"}
PROJECTS_POSTGRES = "projects-postgres"
PROJECTS_NETWORK = "projects_database"
PROJECTS_STORE = (PROJECTS_NETWORK, "projects_data", "projects")
STORAGE_POSTGRES = "storage-postgres"
STORAGE_STORE = ("storage_database", "storage_data", "storage")
PROJECTS_POSTGRES_STORES = {PROJECTS_POSTGRES: PROJECTS_STORE, STORAGE_POSTGRES: STORAGE_STORE}
LOCAL_POSTGRES = SANDBOX_POSTGRES | PROJECTS_POSTGRES_STORES
SANDBOX_SERVICES = CORE_SERVICES | PROJECTS_SERVICES
PROJECT = "workshop-check"
KUBE_VERSION = "1.33.0"
CHART = CHARTS / "prism3d"
VALUES = f"image=printer:alpha,publicUrl={PUBLIC_URL},existingSecret=auth,settingsKeySecret=settings"
FULL = f"{VALUES},projects.image=projects:alpha"
WORKSHOP_CHART_DATABASES = {
    "host": "DATABASE_URL",
    "machines": "PRISM3D_MACHINES_DATABASE_URL",
    "filament": "PRISM3D_FILAMENT_DATABASE_URL",
    "production": "PRISM3D_PRODUCTION_DATABASE_URL",
}
PROJECT_CHART_DATABASES = {"projects": "PRISM3D_PROJECTS_DATABASE_URL", "storage": "PRISM3D_STORAGE_DATABASE_URL"}
WORKSHOP_SQLITE_DIR = "/var/lib/prism3d/database"
WORKSHOP_SQLITE_CLAIM = "workshop-databases"
PROJECT_STORAGE_DIR = "/var/lib/project-storage"
INVALID = (
    "replicas=2",
    "projects.enabled=false",
    "publicUrl=http://insecure.test",
    "otlpHost=https://user@host",
    "mode=standalone",
    "filamentImage=filament:alpha",
    "database.host=mysql",
    "database.filament=",
    "database.production=null",
    "database.storage=true",
    "database.printers=sqlite",
    "sqlite.size=",
    "existingSecret=",
)


class Rule(Enum):
    DATABASE_NETWORK_INTERNAL = "the database network must be internal"
    ONE_LOOPBACK_PORT = "exactly one port may be published, on 127.0.0.1"
    PROXY_PORT = "the proxy must publish its port 8080"
    ONE_PRINTER_SERVICE = "the printer service must run once, under a fixed container name"
    POSTGRES_VOLUME = "Postgres must keep its data in its own named volume"
    POSTGRES_NETWORK = "Postgres must be on its private database network only"
    POSTGRES_ENVIRONMENT = "local Postgres must initialize the database and user used by its consumers"
    SQLITE_VOLUME = "only the owner processes must mount their database directory on a writable local volume"
    PROXY_NETWORK = "the proxy must be on the default network only"
    SCHEMA_SERVICE = "workshop-schema must run only the migration command in the workshop image"
    SCHEMA_DATABASE = "workshop-schema must receive exactly the selected database and workflow configuration"
    SCHEMA_WAITS = "workshop-schema must wait for installed local databases only"
    APP_WAITS_FOR_SCHEMA = "the app must wait only for successful workshop schema completion"
    PROXY_WAITS = "the proxy must wait for healthy Prism3D, plus Tailscale startup if present"
    COMPOSE_PROBE = "the service must keep its local health check"
    COMPOSE_APP_ENV = "Prism3D must receive its database settings and keys"
    PRIVATE_ENVIRONMENT = "only the designated process may receive private settings"
    PROXY_RUNTIME = "Caddy must run as the ingress directory owner with writable XDG homes"
    SOCKET_MOUNTS = "only Prism3D, Caddy (read-only) and the Helm directory initializer may mount the private ingress"
    SOCKET_PATH = "Prism3D must listen on the private ingress socket"
    SOCKET_VOLUME = "the trusted ingress must use the private, memory-backed volume"
    SOCKET_INIT = "the init container must create the private ingress directory as UID/GID 10001 with mode 0700"
    CADDY_FILAMENT_UPSTREAM = "Caddy must send all Filament routes only to the fixed private Unix socket"
    CADDY_ADDRESS_HEADERS = "Caddy must overwrite both trusted Filament address headers on the Unix socket route"
    APP_PUBLIC_URL = "the app must receive the public URL"
    APP_DATABASE_NETWORK = "the app must be on the database network"
    NO_TELEMETRY = "telemetry must be off unless its overlay is added"
    STAGING_VOLUME = "without the workflow there must be no staging volume"
    PROJECTS_KEPT = "without the workflow Projects must still run"
    STAGING_DIRECTORY = "without the workflow Projects must not get a staging directory"
    WORKFLOW_PROFILE = "Production registration and proxy routing must use the selected workflow profile"
    SERVICES = "unexpected set of services"
    VOLUMES = "unexpected set of volumes"
    PROXY_PROFILES = "the proxy must be told Projects and the workflow are off, and nothing else"
    POSTGRES_REMOVED = "an external database must remove the Postgres service"
    POSTGRES_VOLUME_REMOVED = "an external database must remove the Postgres volume"
    MISSING_DATABASE_URL = "external Compose accepted a missing required database URL"
    APP_DATABASE_URL = "the app must use the external database URL"
    PROJECTS_STARTUP = "Projects must start independently of the workshop migration gate"
    PROJECTS_DATA_DIRECTORY = "Projects and Storage must keep their local databases in the persistent data directory"
    INGRESS_POLICY = "the chart must ship the checked-in Caddyfile"
    HEALTH_POLICY = "the chart must ship the checked-in health.yaml"
    ONE_REPLICA = "the workshop must run one replica"
    SERVICE_ACCOUNT_TOKEN = "the pod must not mount a service account token"
    SERVICE = "the Service must be ClusterIP, target only the proxy, and publish before ready"
    PROXY_PROBE = "the proxy must be ready on /health"
    PRINTER_CONTAINER = "Prism3D must be a normal server container with its startup probe"
    SCHEMA_INIT = "workshop-schema must only run migrations for the selected configuration"
    IMAGE = "the container must use the image it was given"
    APP_PROBE = "the app must probe its own listener for readiness"
    CHART_DATABASE = "the app must receive only the selected owner SQLite paths or PostgreSQL Secret references"
    CHART_SQLITE_CLAIM = "the workshop's SQLite files need one persistent local claim mounted only by their owners"
    CHART_SQLITE_INIT = "the init container must prepare the private database directory before migration"
    PRINTER_ENVIRONMENT = "Prism3D must bind to loopback and read its session key from the Secret"
    SETTINGS_KEY = "Prism3D must read the settings encryption key from its private mount"
    PROJECTS_ENVIRONMENT = "Projects must bind to loopback"
    PRINTER_MOUNTS = "the printer service must mount providers and staging read-only"
    PROXY_MOUNTS = "the proxy must mount only the ingress policy and private ingress, read-only"
    TELEMETRY_DESTINATION = "telemetry must receive the OTLP host"
    TELEMETRY_FILAMENT = "telemetry must probe mounted Filament on the Prism3D TCP listener"
    CONTAINERS = "unexpected set of containers"
    STAGING_MOUNT = "without the workflow the pod must have no staging volume"
    ACCEPTED_INVALID = "the chart accepted a setting it must refuse"
    DATABASE_SERVICE = "the database Service must be headless"
    DATABASE_CLAIM = "the database must keep its data in a claim named data"
    DATABASE_SECRET = "the database chart must not create a Secret"


def _waits_for(service: object, expected: dict[str, str]) -> bool:
    depends = mapping(at(service, "depends_on"))
    return keys(depends) == sorted(expected) and all(
        at(depends, name, "condition") == condition and at(depends, name, "required") is not False
        for name, condition in expected.items()
    )


def _combined_probe(port: int, *options: str) -> list[str]:
    base = f"http://127.0.0.1:{port}"
    return ["curl", "-fsS", "--fail-early", *options, f"{base}/health", f"{base}/api/filament/health"]


def _check_compose_startup(
    found: Findings,
    services: dict[str, object],
    databases: dict[str, str],
    postgres: dict[str, tuple[str, str, str]],
    *,
    external: bool,
) -> None:
    _check_schema_service(found, services, databases, postgres, external=external)
    found.expect(
        Rule.APP_WAITS_FOR_SCHEMA,
        _waits_for(at(services, "prism3d"), {"workshop-schema": "service_completed_successfully"}),
        "prism3d",
    )
    proxy_waits = {"prism3d": "service_healthy"}
    if "tailscale" in services:
        proxy_waits["tailscale"] = "service_started"
    found.expect(Rule.PROXY_WAITS, _waits_for(at(services, "proxy"), proxy_waits))
    probes = {
        "prism3d": ["CMD", *_combined_probe(8080)],
        "proxy": ["CMD", "wget", "-q", "-O", "/dev/null", "http://127.0.0.1:8080/health"],
    }
    for app, probe in probes.items():
        found.expect(Rule.COMPOSE_PROBE, at(services, app, "healthcheck", "test") == probe, app)


def _check_schema_service(
    found: Findings,
    services: dict[str, object],
    databases: dict[str, str],
    postgres: dict[str, tuple[str, str, str]],
    *,
    external: bool,
) -> None:
    schema = at(services, "workshop-schema")
    found.expect(Rule.SCHEMA_SERVICE, _is_one_shot_migration(schema, at(services, "prism3d", "build")))
    networks = ["default"] if external else sorted(network for network, _, _ in postgres.values())
    found.expect(
        Rule.SCHEMA_DATABASE,
        at(schema, "environment") == databases
        and keys(at(schema, "networks")) == networks
        and at(schema, "network_mode") == (None if networks else "none"),
    )
    found.expect(
        Rule.SCHEMA_WAITS,
        _waits_for(schema, dict.fromkeys(postgres, "service_healthy")),
    )


def _is_one_shot_migration(schema: object, app_build: object) -> bool:
    one_shot = {"entrypoint": ["prism3d", "migrate"], "command": None, "restart": "no"}
    return (
        at(schema, "build") == app_build
        and at(schema, "build", "target") == "prism3d"
        and {key: at(schema, key) for key in one_shot} == one_shot
        and not any(at(schema, key) for key in ("ports", "healthcheck"))
        and len(sequence(at(schema, "volumes"))) == 1
    )


def _compose_socket_mounts(service: object) -> list[object]:
    return [
        mount
        for mount in sequence(at(service, "volumes"))
        if at(mount, "source") == "workshop_ingress" or at(mount, "target") in (SOCKET_DIR, SOCKET)
    ]


def _check_compose_socket_volume(found: Findings, volume: object) -> None:
    driver_opts = at(volume, "driver_opts")
    opts = at(driver_opts, "o")
    found.expect(
        Rule.SOCKET_VOLUME,
        at(volume, "driver") == "local"
        and isinstance(opts, str)
        and sorted(opts.split(",")) == ["gid=10001", "mode=0700", "size=1m", "uid=10001"]
        and at(driver_opts, "type") == at(driver_opts, "device") == "tmpfs",
    )


def _compose_socket_mount_is_private(mounts: list[object], read_only: bool) -> bool:
    mount = at(mounts, 0)
    return (
        len(mounts) == 1
        and at(mount, "type") == "volume"
        and at(mount, "source") == "workshop_ingress"
        and at(mount, "target") == SOCKET_DIR
        and at(mount, "read_only") in ((True,) if read_only else (None, False))
        and at(mount, "volume") in (None, {})
    )


def _check_compose_ingress(found: Findings, config: object, services: dict[str, object]) -> None:
    _check_compose_socket_volume(found, at(config, "volumes", "workshop_ingress"))
    for name, service in services.items():
        mounts = _compose_socket_mounts(service)
        valid = (
            _compose_socket_mount_is_private(mounts, name == "proxy") if name in ("prism3d", "proxy") else not mounts
        )
        found.expect(Rule.SOCKET_MOUNTS, valid and not at(service, "volumes_from"), name)
    found.expect(
        Rule.PROXY_RUNTIME,
        at(services, "proxy", "user") == INGRESS_OWNER
        and all(at(services, "proxy", "environment", key) == value for key, value in CADDY_HOME.items()),
    )


def _check_compose_workshop(
    found: Findings,
    config: object,
    databases: dict[str, str],
    session_key: str,
    postgres: dict[str, tuple[str, str, str]],
    *,
    external: bool = False,
) -> None:
    services = mapping(at(config, "services"))
    _check_compose_startup(found, services, databases, postgres, external=external)
    _check_compose_ingress(found, config, services)
    _check_database_volume(found, config, DATABASE_VOLUME, DATABASE_DIR, {"workshop-schema", "prism3d"})
    expected = {**databases, SESSION_KEY: session_key, SETTINGS_KEY_FILE: "/var/lib/prism3d/settings/key"}
    app_env = mapping(at(services, "prism3d", "environment"))
    owner_keys = {*SANDBOX_DATABASES, PRODUCTION_DATABASE} | expected.keys()
    found.expect(Rule.COMPOSE_APP_ENV, {k: v for k, v in app_env.items() if k in owner_keys} == expected)
    found.expect(Rule.SOCKET_PATH, at(services, "prism3d", "environment", SOCKET_ENV) == SOCKET)
    for name, service in services.items():
        if name == "workshop-schema":  # Already checked against its exact environment.
            continue
        forbidden = LEGACY_FILAMENT_ENV.copy()
        if name != "prism3d":
            forbidden |= PRIVATE_ENV | SQLITE_PATHS.keys()
        if name != "projects":
            forbidden.add(STORAGE_DATABASE)
        if name not in ("projects", "prism3d"):
            forbidden.add("DATABASE_URL")
        found.expect(Rule.PRIVATE_ENVIRONMENT, not forbidden.intersection(keys(at(service, "environment"))), name)


def _local_postgres(workflow: bool) -> dict[str, tuple[str, str, str]]:
    return {name: data for name, data in SANDBOX_POSTGRES.items() if workflow or name != PRODUCTION_POSTGRES}


def _workflow_settings(history: str, enabled: bool, url: str | None = None) -> dict[str, str]:
    if not enabled:
        return {"WORKFLOW_PROFILE": "without_workflow", PRODUCTION_DATABASE: "", HOST_HISTORY: ""}
    return {"WORKFLOW_PROFILE": "with_workflow", HOST_HISTORY: history} | (
        {PRODUCTION_DATABASE: url} if url is not None else {}
    )


def _check_sandbox_databases(found: Findings, config: object, stores: dict[str, tuple[str, str, str]]) -> None:
    for name, (network, volume, db) in stores.items():
        service = at(config, "services", name)
        found.expect(Rule.DATABASE_NETWORK_INTERNAL, at(config, "networks", network, "internal") is True, network)
        found.expect(
            Rule.POSTGRES_VOLUME,
            at(service, "volumes", 0, "source") == volume
            and at(service, "volumes", 0, "target") == "/var/lib/postgresql/data",
            name,
        )
        found.expect(Rule.POSTGRES_NETWORK, keys(at(service, "networks")) == [network], name)
        found.expect(
            Rule.POSTGRES_ENVIRONMENT,
            at(service, "environment", "POSTGRES_DB") == at(service, "environment", "POSTGRES_USER") == db,
            name,
        )
        found.expect(
            Rule.COMPOSE_PROBE,
            at(service, "healthcheck", "test") == ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", db, "-d", db],
            name,
        )
        if name in SANDBOX_POSTGRES:
            found.expect(
                Rule.APP_DATABASE_NETWORK, network in keys(at(config, "services", "prism3d", "networks")), network
            )
    for name in sorted(LOCAL_POSTGRES.keys() - stores.keys()):
        network, volume, _ = LOCAL_POSTGRES[name]
        found.expect(Rule.POSTGRES_VOLUME_REMOVED, at(config, "volumes", volume) is None, volume)
        found.expect(Rule.APP_DATABASE_NETWORK, at(config, "networks", network) is None, network)


def _check_database_volume(found: Findings, config: object, source: str, directory: str, consumers: set[str]) -> None:
    found.expect(Rule.SQLITE_VOLUME, _is_local_disk_volume(at(config, "volumes", source)), source)
    for name, service in mapping(at(config, "services")).items():
        mounts = [
            mount
            for mount in sequence(at(service, "volumes"))
            if at(mount, "source") == source or at(mount, "target") == directory
        ]
        valid = _is_writable_database_mount(mounts, source, directory) if name in consumers else not mounts
        found.expect(Rule.SQLITE_VOLUME, valid, name)


def _is_local_disk_volume(volume: object) -> bool:
    return (
        volume is not None
        and at(volume, "driver") in (None, "local")
        and not at(volume, "driver_opts")
        and not at(volume, "external")
    )


def _is_writable_database_mount(mounts: list[object], source: str, directory: str) -> bool:
    mount = at(mounts, 0)
    return (
        len(mounts) == 1
        and at(mount, "type") == "volume"
        and at(mount, "source") == source
        and at(mount, "target") == directory
        and not at(mount, "read_only")
        and at(mount, "volume") in (None, {})
    )


def _check_projects_database(
    found: Findings, config: object, url: str | None, storage_url: str | None, local: set[str]
) -> None:
    services = mapping(at(config, "services"))
    projects = at(services, "projects")
    if projects is None:
        return  # The service-set check already reports an omitted Projects service.
    networks = {PROJECTS_POSTGRES_STORES[name][0]: name for name in local}
    private = all(
        {name for name, service in services.items() if network in keys(at(service, "networks"))}
        == {"projects", postgres}
        for network, postgres in networks.items()
    )
    found.expect(
        Rule.APP_DATABASE_NETWORK, set(keys(at(projects, "networks"))) == {"default", *networks} and private, "projects"
    )
    env = at(projects, "environment")
    found.expect(Rule.APP_DATABASE_URL, at(env, "DATABASE_URL") == url, "projects")
    found.expect(Rule.APP_DATABASE_URL, at(env, STORAGE_DATABASE) == storage_url, "storage")
    found.expect(Rule.PROJECTS_STARTUP, _waits_for(projects, dict.fromkeys(local, "service_healthy")))
    directory = "/var/lib/project-storage"
    found.expect(Rule.PROJECTS_DATA_DIRECTORY, at(env, "PROJECT_STORAGE_DATA_DIR") == directory)
    _check_database_volume(found, config, "projects_storage", directory, {"projects"})


def _projects_postgres_stores(
    services: set[str], *, postgres: bool, storage_postgres: bool
) -> dict[str, tuple[str, str, str]]:
    if "projects" not in services:
        return {}
    if postgres:
        return PROJECTS_POSTGRES_STORES
    return {STORAGE_POSTGRES: STORAGE_STORE} if storage_postgres else {}


def _local_store_url(stores: dict[str, tuple[str, str, str]], service: str) -> str | None:
    if service not in stores:
        return None
    _, _, database = stores[service]
    return f"postgres://{database}@{service}/{database}"


def _sandbox_workshop(
    config: object, services: set[str], *, workflow: bool = True, postgres: bool = False, storage_postgres: bool = False
) -> Findings:
    found = Findings()
    workshop_stores = _local_postgres(workflow) if postgres else {}
    projects_stores = _projects_postgres_stores(services, postgres=postgres, storage_postgres=storage_postgres)
    stores = workshop_stores | projects_stores
    found.expect(Rule.SERVICES, keys(at(config, "services")) == sorted(services | stores.keys()))
    _check_sandbox_databases(found, config, stores)
    expected = (
        SQLITE_PATHS
        | (SANDBOX_DATABASES if postgres else {})
        | _workflow_settings(SANDBOX_HOST_HISTORY, workflow, SANDBOX_PRODUCTION_URL if postgres else None)
    )
    _check_compose_workshop(found, config, expected, "", workshop_stores)
    if "projects" in services:
        _check_projects_database(
            found,
            config,
            _local_store_url(projects_stores, PROJECTS_POSTGRES),
            _local_store_url(projects_stores, STORAGE_POSTGRES),
            set(projects_stores),
        )
    return found


def check_default(
    config: object, public_url: str, *, postgres: bool = False, storage_postgres: bool = False
) -> list[Problem]:
    """One loopback port and SQLite unless the named local Postgres overlay is applied."""
    found = _sandbox_workshop(config, SANDBOX_SERVICES, postgres=postgres, storage_postgres=storage_postgres)
    services = mapping(at(config, "services"))
    published = [at(port, "host_ip") for service in services.values() for port in sequence(at(service, "ports"))]
    found.expect(Rule.ONE_LOOPBACK_PORT, published == ["127.0.0.1"])
    found.expect(Rule.PROXY_PORT, at(services, "proxy", "ports", 0, "target") == 8080)
    found.expect(
        Rule.ONE_PRINTER_SERVICE,
        at(services, "prism3d", "scale") == 1 and at(services, "prism3d", "container_name") == f"{PROJECT}-prism3d-1",
    )
    found.expect(Rule.PROXY_NETWORK, keys(at(services, "proxy", "networks")) == ["default"])
    for app in ("prism3d", "projects"):
        found.expect(Rule.APP_PUBLIC_URL, at(services, app, "environment", "PRISM3D_PUBLIC_URL") == public_url, app)
    found.expect(Rule.NO_TELEMETRY, "telemetry" not in services)
    return found.problems


def check_no_workflow(config: object, *, search: bool = True, postgres: bool = False) -> list[Problem]:
    services = SANDBOX_SERVICES if search else SANDBOX_SERVICES - {"searxng"}
    found = _sandbox_workshop(config, services, workflow=False, postgres=postgres)
    found.expect(Rule.STAGING_VOLUME, at(config, "volumes", "project_staging") is None)
    found.expect(Rule.PROJECTS_KEPT, at(config, "services", "projects") is not None)
    found.expect(
        Rule.STAGING_DIRECTORY, at(config, "services", "projects", "environment", "PROJECT_STAGING_DIR") in (None, "")
    )
    found.expect(
        Rule.WORKFLOW_PROFILE, at(config, "services", "proxy", "environment", "WORKFLOW_PROFILE") == "without_workflow"
    )
    return found.problems


def check_no_projects(config: object, *, postgres: bool = False) -> list[Problem]:
    found = _sandbox_workshop(config, CORE_SERVICES, workflow=False, postgres=postgres)
    _check_no_projects_compose(found, config, postgres=postgres)
    return found.problems


def _check_no_projects_compose(found: Findings, config: object, *, postgres: bool) -> None:
    volumes = {"prism3d_settings", "workshop_ingress", DATABASE_VOLUME}
    if postgres:
        volumes.update(volume for _, volume, _ in _local_postgres(False).values())
    found.expect(Rule.VOLUMES, keys(at(config, "volumes")) == sorted(volumes))
    found.expect(
        Rule.PROXY_PROFILES,
        at(config, "services", "proxy", "environment")
        == {**CADDY_HOME, "PROJECTS_PROFILE": "without_projects", "WORKFLOW_PROFILE": "without_workflow"},
    )


def check_external_database(
    config: object,
    database_url: str,
    filament_database_url: str,
    session_key: str,
    *,
    projects_url: str | None,
    workflow: bool,
    storage_url: str | None = None,
    production_url: str = PRODUCTION_DATABASE_URL,
) -> list[Problem]:
    found = Findings()
    services = mapping(at(config, "services"))
    for name, (_, volume, _) in LOCAL_POSTGRES.items():
        found.expect(Rule.POSTGRES_REMOVED, name not in services, name)
        found.expect(Rule.POSTGRES_VOLUME_REMOVED, at(config, "volumes", volume) is None, volume)
    installed = CORE_SERVICES | (PROJECTS_SERVICES if projects_url is not None else set())
    found.expect(Rule.SERVICES, set(services) == installed)
    found.expect(
        Rule.APP_DATABASE_NETWORK,
        keys(at(services, "prism3d", "networks")) == ["default"]
        and not {network for network, _, _ in LOCAL_POSTGRES.values()}.intersection(keys(at(config, "networks"))),
        "prism3d",
    )
    if projects_url is not None:
        _check_projects_database(found, config, projects_url, storage_url, set())
    else:
        _check_no_projects_compose(found, config, postgres=False)
    _check_compose_workshop(
        found,
        config,
        {
            **SQLITE_PATHS,
            "DATABASE_URL": database_url,
            MACHINES_DATABASE: MACHINES_DATABASE_URL,
            FILAMENT_DATABASE: filament_database_url,
            **_workflow_settings(EXTERNAL_HOST_HISTORY, workflow, production_url),
        },
        session_key,
        {},
        external=True,
    )
    return found.problems


def check_telemetry_overlay(config: object) -> list[Problem]:
    found = _sandbox_workshop(config, SANDBOX_SERVICES | {"telemetry"})
    found.expect(
        Rule.TELEMETRY_FILAMENT,
        at(config, "services", "telemetry", "environment", "FILAMENT_HEALTH_URL")
        == "http://prism3d:8080/api/filament/health",
    )
    return found.problems


def telemetry_image(config: object) -> str:
    image = at(config, "services", "telemetry", "image")
    if not isinstance(image, str):
        raise ToolError("workshop: the telemetry overlay names no collector image")
    return image


def _containers(pod: object) -> dict[str, object]:
    return index(at(pod, "containers"))


def _probe(url: str) -> list[str]:
    return ["curl", "-fsS", "--max-time", "3", url]


def _auth_secret(key: str, *, env: str | None = None) -> dict[str, object]:
    return {"name": env or key, "valueFrom": {"secretKeyRef": {"name": "auth", "key": key}}}


def _check_helm_startup(found: Findings, pod: object) -> None:
    init = index(at(pod, "initContainers"))
    apps = _containers(pod)
    _check_schema_init(found, at(init, "workshop-schema"), apps)
    prism3d = at(apps, "prism3d")
    found.expect(
        Rule.PRINTER_CONTAINER,
        "prism3d" not in init
        and at(prism3d, "command") == ["prism3d"]
        and at(prism3d, "restartPolicy") is None
        and at(prism3d, "securityContext") == {"runAsUser": 10001, "allowPrivilegeEscalation": False}
        and at(prism3d, "startupProbe", "exec", "command") == _probe("http://127.0.0.1:8082/health"),
    )
    readiness = at(prism3d, "readinessProbe")
    timeout = at(readiness, "timeoutSeconds")
    # curl's three-second limit applies to each request, not the combined probe.
    found.expect(
        Rule.APP_PROBE,
        at(readiness, "exec", "command") == _combined_probe(8082, "--max-time", "3")
        and type(timeout) is int
        and timeout > 6,
        "prism3d",
    )


def _helm_workflow(workflow: bool) -> dict[str, object]:
    env: dict[str, object] = {
        "WORKFLOW_PROFILE": {"name": "WORKFLOW_PROFILE", "value": "with_workflow" if workflow else "without_workflow"},
    }
    if workflow:
        env[HOST_HISTORY] = _auth_secret(HOST_HISTORY)
    return env


def _sqlite_path_key(owner: str) -> str:
    return f"PRISM3D_{owner.upper()}_SQLITE_PATH"


WORKSHOP_DATABASE_ENV = {*WORKSHOP_CHART_DATABASES.values(), *map(_sqlite_path_key, WORKSHOP_CHART_DATABASES)}


def _check_schema_init(found: Findings, schema: object, apps: dict[str, object]) -> None:
    prism3d = at(apps, "prism3d")
    shared = WORKSHOP_DATABASE_ENV | {"PROJECTS_PROFILE", "WORKFLOW_PROFILE", HOST_HISTORY}
    env = [var for var in sequence(at(prism3d, "env")) if at(var, "name") in shared]
    found.expect(
        Rule.SCHEMA_INIT,
        at(schema, "command") == ["prism3d", "migrate"]
        and at(schema, "image") == at(prism3d, "image")
        and at(schema, "securityContext") == {"runAsUser": 10001, "allowPrivilegeEscalation": False}
        and sorted(sequence(at(schema, "env")), key=lambda var: str(at(var, "name")))
        == sorted(env, key=lambda var: str(at(var, "name")))
        and not at(schema, "envFrom")
        and not any(
            at(schema, key) for key in ("args", "restartPolicy", "startupProbe", "readinessProbe", "livenessProbe")
        )
        and "workshop-schema" not in apps,
    )


def _helm_socket_mounts(container: object) -> list[object]:
    return [
        mount
        for mount in sequence(at(container, "volumeMounts"))
        if at(mount, "name") == "workshop-ingress" or at(mount, "mountPath") in (SOCKET_DIR, SOCKET)
    ]


INGRESS_SECURITY_CONTEXT = {"runAsUser": 10001, "runAsGroup": 10001, "allowPrivilegeEscalation": False}


def _check_helm_ingress_setup(found: Findings, setup: object, image: object) -> None:
    found.expect(
        Rule.SOCKET_INIT,
        at(setup, "image") == image
        and at(setup, "command") == ["install", "-d", "-m", "0700", "/ingress/private"]
        and at(setup, "securityContext") == INGRESS_SECURITY_CONTEXT
        and at(setup, "volumeMounts") == [{"name": "workshop-ingress", "mountPath": "/ingress"}]
        and not any(at(setup, key) for key in ("args", "restartPolicy")),
    )


def _check_helm_proxy(found: Findings, proxy: object, socket_mount: dict[str, str]) -> None:
    proxy_env = index(at(proxy, "env"))
    found.expect(
        Rule.PROXY_RUNTIME,
        at(proxy, "securityContext") == INGRESS_SECURITY_CONTEXT
        and all(at(proxy_env, key, "value") == value for key, value in CADDY_HOME.items()),
    )
    proxy_mounts = [
        {"name": "ingress", "mountPath": "/etc/caddy", "readOnly": True},
        {**socket_mount, "readOnly": True},
    ]
    found.expect(
        Rule.PROXY_MOUNTS,
        sorted(sequence(at(proxy, "volumeMounts")), key=lambda mount: str(at(mount, "name"))) == proxy_mounts,
    )


def _check_helm_ingress(found: Findings, pod: object) -> None:
    volume = at(index(at(pod, "volumes")), "workshop-ingress")
    found.expect(
        Rule.SOCKET_VOLUME, volume == {"name": "workshop-ingress", "emptyDir": {"medium": "Memory", "sizeLimit": "1Mi"}}
    )
    apps = _containers(pod)
    init = index(at(pod, "initContainers"))
    workshop = at(apps, "prism3d")
    _check_helm_ingress_setup(found, at(init, "ingress-directory"), at(workshop, "image"))
    private = {"name": "workshop-ingress", "mountPath": SOCKET_DIR, "subPath": "private"}
    found.expect(Rule.SOCKET_MOUNTS, _helm_socket_mounts(workshop) == [private], "prism3d")
    _check_helm_proxy(found, at(apps, "proxy"), private)
    peers = [container for name, container in apps.items() if name not in ("prism3d", "proxy")]
    peers += [container for name, container in init.items() if name != "ingress-directory"]
    for peer in peers:
        found.expect(Rule.SOCKET_MOUNTS, not _helm_socket_mounts(peer), str(at(peer, "name")))


def _check_helm_identity(found: Findings, workshop: object, volumes: object) -> None:
    prism3d = index(at(workshop, "env"))
    found.expect(
        Rule.PRINTER_ENVIRONMENT,
        at(prism3d, "PRISM3D_BIND", "value") == "127.0.0.1:8082"
        and at(prism3d, SESSION_KEY) == _auth_secret(SESSION_KEY),
    )
    found.expect(Rule.SOCKET_PATH, at(prism3d, SOCKET_ENV, "value") == SOCKET)
    found.expect(
        Rule.SETTINGS_KEY,
        at(prism3d, SETTINGS_KEY_FILE, "value") == "/run/prism3d/settings/key"
        and at(index(at(workshop, "volumeMounts")), "settings")
        == {"name": "settings", "mountPath": "/run/prism3d/settings", "readOnly": True}
        and at(index(volumes), "settings", "secret")
        == {"secretName": "settings", "items": [{"key": "key", "path": "key"}]},
    )


def _check_helm_workshop(found: Findings, pod: object, *, workflow: bool) -> None:
    _check_helm_startup(found, pod)
    _check_helm_ingress(found, pod)
    _check_helm_identity(found, at(_containers(pod), "prism3d"), at(pod, "volumes"))
    env = index(at(_containers(pod), "prism3d", "env"))
    found.expect(
        Rule.WORKFLOW_PROFILE,
        {name: env[name] for name in ("WORKFLOW_PROFILE", HOST_HISTORY) if name in env} == _helm_workflow(workflow),
    )
    for container in (*sequence(at(pod, "containers")), *sequence(at(pod, "initContainers"))):
        name = str(at(container, "name"))
        if name == "workshop-schema":
            continue
        forbidden = LEGACY_FILAMENT_ENV if name == "prism3d" else PRIVATE_ENV | LEGACY_FILAMENT_ENV
        found.expect(
            Rule.PRIVATE_ENVIRONMENT,
            not forbidden.intersection(field(at(container, "env"), "name")) and not at(container, "envFrom"),
            name,
        )


def _check_pod(
    found: Findings, kinds: dict[str, object], containers: dict[str, object], policy: str, health: str
) -> None:
    """One replica behind the proxy, with the ingress and health policies this checkout ships."""
    pod = at(kinds, "StatefulSet", "spec", "template", "spec")
    service = at(kinds, "Service", "spec")
    found.expect(Rule.INGRESS_POLICY, at(kinds, "ConfigMap", "data", "Caddyfile") == policy)
    found.expect(Rule.HEALTH_POLICY, at(kinds, "ConfigMap", "data", "health.yaml") == health)
    found.expect(Rule.ONE_REPLICA, at(kinds, "StatefulSet", "spec", "replicas") == 1)
    found.expect(Rule.SERVICE_ACCOUNT_TOKEN, at(pod, "automountServiceAccountToken") is False)
    found.expect(
        Rule.SERVICE,
        at(service, "type") == "ClusterIP"
        and field(at(service, "ports"), "targetPort") == ["proxy"]
        and at(service, "publishNotReadyAddresses"),
    )
    found.expect(
        Rule.PROXY_PROBE, at(containers, "proxy", "readinessProbe", "httpGet") == {"path": "/health", "port": "proxy"}
    )
    _check_helm_workshop(found, pod, workflow=True)


def _check_apps(
    found: Findings, containers: dict[str, object], env: dict[str, dict[str, object]], telemetry: str, public_url: str
) -> None:
    """Verify the supplied images and keep the existing Projects and public origin checks."""
    images = {
        "prism3d": "printer:alpha",
        "projects": "projects:alpha",
        "telemetry": telemetry,
    }
    for name, image in images.items():
        found.expect(Rule.IMAGE, at(containers, name, "image") == image, name)
    found.expect(
        Rule.APP_PROBE,
        at(containers, "projects", "readinessProbe", "exec", "command") == _probe("http://127.0.0.1:8084/health"),
        "projects",
    )
    for app in ("prism3d", "projects"):
        found.expect(Rule.APP_PUBLIC_URL, at(env.get(app), "PRISM3D_PUBLIC_URL", "value") == public_url, app)


def _check_environment(
    found: Findings, containers: dict[str, object], env: dict[str, dict[str, object]], otlp_host: str
) -> None:
    """Each app binds its own loopback port and receives only the Secrets and mounts it needs."""
    found.expect(
        Rule.PROJECTS_ENVIRONMENT,
        at(env.get("projects"), "PROJECT_BIND", "value") == "127.0.0.1:8084",
    )
    mounts = index(at(containers, "prism3d", "volumeMounts"))
    found.expect(Rule.PRINTER_MOUNTS, at(mounts, "providers", "readOnly") and at(mounts, "staging", "readOnly"))
    found.expect(Rule.TELEMETRY_DESTINATION, at(env.get("telemetry"), "PRISM3D_OTLP_HOST", "value") == otlp_host)
    found.expect(
        Rule.TELEMETRY_FILAMENT,
        at(env.get("telemetry"), "FILAMENT_HEALTH_URL", "value") == "http://127.0.0.1:8082/api/filament/health",
    )


def check_full_chart(
    rendered: Sequence[object], policy: str, health: str, telemetry: str, public_url: str, otlp_host: str
) -> list[Problem]:
    """The chart with every option on: providers, Projects storage, connectors and telemetry."""
    found = Findings()
    kinds = by_kind(rendered)
    pod = at(kinds, "StatefulSet", "spec", "template", "spec")
    containers = _containers(pod)
    env = {name: index(at(container, "env")) for name, container in containers.items()}
    found.expect(Rule.CONTAINERS, field(at(pod, "containers"), "name") == ["prism3d", "projects", "proxy", "telemetry"])
    _check_pod(found, kinds, containers, policy, health)
    _check_apps(found, containers, env, telemetry, public_url)
    _check_environment(found, containers, env, otlp_host)
    return found.problems


def check_minimal_chart(rendered: Sequence[object]) -> list[Problem]:
    """The chart with Projects and the workflow off."""
    found = Findings()
    pod = at(by_kind(rendered), "StatefulSet", "spec", "template", "spec")
    proxy = index(at(index(at(pod, "containers")), "proxy", "env"))
    found.expect(Rule.CONTAINERS, field(at(pod, "containers"), "name") == ["prism3d", "proxy"])
    _check_helm_workshop(found, pod, workflow=False)
    found.expect(
        Rule.VOLUMES,
        [name for name in field(at(pod, "volumes"), "name") if name != WORKSHOP_SQLITE_CLAIM]
        == ["ingress", "workshop-ingress", "settings"],
    )
    found.expect(
        Rule.PROXY_PROFILES,
        at(proxy, "PROJECTS_PROFILE", "value") == "without_projects"
        and at(proxy, "WORKFLOW_PROFILE", "value") == "without_workflow",
    )
    return found.problems


def check_chart_without_workflow(rendered: Sequence[object]) -> list[Problem]:
    found = Findings()
    pod = at(by_kind(rendered), "StatefulSet", "spec", "template", "spec")
    projects = index(at(index(at(pod, "containers")), "projects", "env"))
    found.expect(Rule.CONTAINERS, field(at(pod, "containers"), "name") == ["prism3d", "projects", "proxy"])
    _check_helm_workshop(found, pod, workflow=False)
    found.expect(Rule.STAGING_MOUNT, "staging" not in field(at(pod, "volumes"), "name"))
    found.expect(Rule.STAGING_DIRECTORY, "PROJECT_STAGING_DIR" not in projects)
    return found.problems


def _workshop_database_env(postgres: frozenset[str], workflow: bool) -> dict[str, object]:
    installed = WORKSHOP_CHART_DATABASES.copy()
    if not workflow:
        installed.pop("production")
    expected = [_auth_secret(installed[owner]) for owner in installed.keys() & postgres]
    expected.extend(
        {"name": _sqlite_path_key(owner), "value": f"{WORKSHOP_SQLITE_DIR}/{owner}.sqlite3"}
        for owner in installed.keys() - postgres
    )
    return index(expected)


def _check_projects_database_env(
    found: Findings, project_env: dict[str, object], postgres: frozenset[str], installed: bool
) -> None:
    project_db_env = {"projects": "DATABASE_URL", "storage": "PRISM3D_STORAGE_DATABASE_URL"}
    selected = project_db_env.keys() & postgres if installed else set()
    expected_project = {
        project_db_env[owner]: _auth_secret(PROJECT_CHART_DATABASES[owner], env=project_db_env[owner])
        for owner in selected
    }
    found.expect(
        Rule.CHART_DATABASE,
        {name: value for name, value in project_env.items() if name in {*project_db_env.values(), PROJECTS_DATABASE}}
        == expected_project
        and at(project_env, "PROJECT_STORAGE_DATA_DIR", "value") == (PROJECT_STORAGE_DIR if installed else None),
        "projects",
    )


def _check_chart_database_env(
    found: Findings, pod: object, postgres: frozenset[str], *, projects: bool, workflow: bool
) -> None:
    apps = _containers(pod)
    workshop_env = index(at(apps, "prism3d", "env"))
    observed = {name: value for name, value in workshop_env.items() if name in WORKSHOP_DATABASE_ENV}
    profile = "with_projects" if projects else "without_projects"
    found.expect(
        Rule.CHART_DATABASE,
        observed == _workshop_database_env(postgres, workflow)
        and at(workshop_env, "PROJECTS_PROFILE", "value") == profile,
        "prism3d",
    )
    _check_projects_database_env(found, index(at(apps, "projects", "env")), postgres, projects)
    private = WORKSHOP_DATABASE_ENV | set(PROJECT_CHART_DATABASES.values())
    consumers = {**index(at(pod, "initContainers")), **apps}
    for name in consumers.keys() - {"prism3d", "workshop-schema"}:
        unowned = private - {"DATABASE_URL", PROJECT_CHART_DATABASES["storage"]} if name == "projects" else private
        found.expect(Rule.CHART_DATABASE, unowned.isdisjoint(field(at(consumers, name, "env"), "name")), name)


def _check_workshop_sqlite(
    found: Findings, kinds: Mapping[str, object], enabled: bool, *, storage_class: str | None, size: str
) -> None:
    statefulset = at(kinds, "StatefulSet")
    pod = at(statefulset, "spec", "template", "spec")
    claim = at(kinds, "PersistentVolumeClaim")
    volume = at(index(at(pod, "volumes")), WORKSHOP_SQLITE_CLAIM)
    mounts = claim_mounts(pod, WORKSHOP_SQLITE_CLAIM)
    name = "workshop-database-directory"
    setup = at(index(at(pod, "initContainers")), name)
    if not enabled:
        found.expect(Rule.CHART_SQLITE_CLAIM, (claim, volume, mounts, setup) == (None, None, {}, None))
        return
    private = {"name": WORKSHOP_SQLITE_CLAIM, "mountPath": WORKSHOP_SQLITE_DIR, "subPath": "private"}
    root = {"name": WORKSHOP_SQLITE_CLAIM, "mountPath": "/database"}
    claim_name = f"{at(statefulset, 'metadata', 'name')}-databases"
    found.expect(
        Rule.CHART_SQLITE_CLAIM,
        retained_claim(claim, volume, claim_name, WORKSHOP_SQLITE_CLAIM, storage_class, size)
        and mounts == {name: root, "workshop-schema": private, "prism3d": private}
        and at(pod, "securityContext") == DATABASE_SECURITY,
    )
    ordered = field(at(pod, "initContainers"), "name")
    relevant = [item for item in ordered if item in (name, "workshop-schema")]
    found.expect(
        Rule.CHART_SQLITE_INIT,
        relevant == [name, "workshop-schema"] and private_directory(setup, at(_containers(pod), "prism3d", "image")),
    )


def check_chart_databases(
    rendered: Sequence[object],
    postgres: frozenset[str] = frozenset(),
    *,
    projects: bool = True,
    workflow: bool = True,
    storage_class: str | None = None,
    size: str = "1Gi",
) -> list[Problem]:
    """SQLite and PostgreSQL are independent per owner, with claims only for installed data."""
    found = Findings()
    kinds = by_kind(rendered)
    pod = at(kinds, "StatefulSet", "spec", "template", "spec")
    _check_chart_database_env(found, pod, postgres, projects=projects, workflow=workflow)
    owners = set(WORKSHOP_CHART_DATABASES) if workflow else set(WORKSHOP_CHART_DATABASES) - {"production"}
    _check_workshop_sqlite(found, kinds, bool(owners - postgres), storage_class=storage_class, size=size)
    return found.problems


def check_database_chart(rendered: Sequence[object]) -> list[Problem]:
    found = Findings()
    kinds = by_kind(rendered)
    found.expect(Rule.DATABASE_SERVICE, at(kinds, "Service", "spec", "clusterIP") == "None")
    found.expect(Rule.ONE_REPLICA, at(kinds, "StatefulSet", "spec", "replicas") == 1)
    found.expect(
        Rule.DATABASE_CLAIM, at(kinds, "StatefulSet", "spec", "volumeClaimTemplates", 0, "metadata", "name") == "data"
    )
    found.expect(Rule.DATABASE_SECRET, "Secret" not in kinds)
    return found.problems


FILAMENT_PATHS = {"/filament", "/filament/*", "/api/filament/*", "/spoolman/*"}


def _matches_filament(route: object) -> bool:
    return any(FILAMENT_PATHS.intersection(sequence(at(match, "path"))) for match in sequence(at(route, "match")))


def _only_matches_filament(route: object) -> bool:
    match = at(route, "match")
    return (
        len(sequence(match)) == 1
        and keys(at(match, 0)) == ["path"]
        and set(sequence(at(match, 0, "path"))) == FILAMENT_PATHS
    )


def _filament_proxy(adapted: object) -> object:
    """Find the single unqualified Filament route and its only handler, a reverse proxy."""
    servers = mapping(at(adapted, "apps", "http", "servers"))
    routes = [
        route for server in servers.values() for route in sequence(at(server, "routes")) if _matches_filament(route)
    ]
    if len(routes) != 1 or not _only_matches_filament(routes[0]):
        return None
    route = routes[0]
    subroutes = at(route, "handle", 0, "routes")
    handlers = at(subroutes, 0, "handle")
    if (
        field(at(route, "handle"), "handler") == ["subroute"]
        and len(sequence(subroutes)) == 1
        and at(subroutes, 0, "match") is None
        and field(handlers, "handler") == ["reverse_proxy"]
    ):
        return at(handlers, 0)
    return None


def check_caddy_filament(adapted: object) -> list[Problem]:
    """Check Caddy's adapted JSON, not the spelling or formatting of its Caddyfile."""
    found = Findings()
    proxy = _filament_proxy(adapted)
    found.expect(
        Rule.CADDY_FILAMENT_UPSTREAM,
        at(proxy, "upstreams") == [{"dial": f"unix/{SOCKET}"}] and at(proxy, "dynamic_upstreams") is None,
    )
    if proxy is not None:
        found.expect(
            Rule.CADDY_ADDRESS_HEADERS,
            at(proxy, "headers", "request")
            == {
                "set": {
                    "X-Prism3d-Client-Address": ["{http.request.remote.host}"],
                    "X-Prism3d-Forwarded-For": ["{http.request.header.X-Forwarded-For}"],
                }
            },
        )
    return found.problems


def _check_caddy() -> None:
    config = "/etc/caddy/Caddyfile"
    mount = f"type=bind,src={CHART / 'Caddyfile'},dst={config},readonly"
    homes = [part for name, value in CADDY_HOME.items() for part in ("-e", f"{name}={value}")]
    for profile in ("with", "without"):
        docker = [
            "docker",
            "run",
            "--rm",
            "--network",
            "none",
            "--user",
            INGRESS_OWNER,
            *homes,
            "--mount",
            mount,
            "-e",
            f"PROJECTS_PROFILE={profile}_projects",
            "-e",
            f"WORKFLOW_PROFILE={profile}_workflow",
            "-e",
            "FILAMENT_UPSTREAM=ignored.invalid:8083",
            "caddy:2-alpine",
            "caddy",
        ]
        run([*docker, "validate", "--config", config], cwd=ROOT)
        adapted = json.loads(output([*docker, "adapt", "--config", config, "--adapter", "caddyfile"], cwd=ROOT))
        require(f"Caddy {profile} Projects and workflow", check_caddy_filament(adapted))


def _check_compose_packages() -> str:
    env = environment({"PRISM3D_PUBLIC_URL": PUBLIC_URL, "PRISM3D_OTLP_HOST": OTLP_HOST, SESSION_KEY: None})

    def compose(*overlays: str) -> object:
        files = [part for overlay in overlays for part in ("-f", overlay)]
        return compose_config(["-p", PROJECT, "-f", "compose.yaml", *files], env)

    no_workflow = "deploy/compose/no-workflow.yaml"
    no_projects = "deploy/compose/no-projects.yaml"
    postgres = "deploy/compose/postgres.yaml"
    for overlays in ((), (postgres,)):
        label = "workshop Compose with local Postgres" if overlays else "workshop Compose"
        require(label, check_default(compose(*overlays), PUBLIC_URL, postgres=bool(overlays)))
        require(
            f"{label} without the workflow",
            check_no_workflow(compose(*overlays, no_workflow), postgres=bool(overlays)),
        )
        require(
            f"{label} without Projects", check_no_projects(compose(*overlays, no_projects), postgres=bool(overlays))
        )
    require(
        "workshop Compose with Postgres only for Storage",
        check_default(compose("e2e/mixed-postgres.yaml"), PUBLIC_URL, storage_postgres=True),
    )
    require(
        "workshop Compose without search or workflow",
        check_no_workflow(compose("deploy/compose/no-searxng.yaml", no_workflow), search=False),
    )
    telemetry_config = compose("deploy/compose/telemetry.yaml")
    require("workshop Compose with telemetry", check_telemetry_overlay(telemetry_config))
    telemetry = telemetry_image(telemetry_config)
    require(
        "workshop Compose with Tailscale",
        _sandbox_workshop(compose("deploy/compose/tailscale.yaml"), SANDBOX_SERVICES | {"tailscale"}).problems,
    )
    _check_external_compose(env)
    return telemetry


def _check_external_compose(env: dict[str, str]) -> None:
    files = ["-p", PROJECT, "-f", "compose.yaml", "-f", "deploy/compose/external-db.yaml"]
    session_key = base64.b64encode(secrets.token_bytes(32)).decode()
    env = env | {
        "PRISM3D_DATABASE_URL": DATABASE_URL,
        MACHINES_DATABASE: MACHINES_DATABASE_URL,
        FILAMENT_DATABASE: FILAMENT_DATABASE_URL,
        SESSION_KEY: session_key,
    }
    command = ["docker", "compose", "--env-file", "/dev/null", *files, "config", "--quiet"]
    for key in ("PRISM3D_DATABASE_URL", MACHINES_DATABASE, FILAMENT_DATABASE):
        require(
            "external workshop",
            [Problem(Rule.MISSING_DATABASE_URL, key)] if succeeds(command, {**env, key: ""}) else [],
        )
    _check_external_case("external databases and local Storage", files, env)
    _check_external_case("all external databases", files, env, storage_url=STORAGE_DATABASE_URL)
    _check_external_case(
        "missing required URLs and an explicit blank Storage URL",
        files,
        env,
        projects_url="",
        production_url="",
        storage_url="",
    )
    _check_external_case("external databases and no workflow", files, env, profile="deploy/compose/no-workflow.yaml")
    _check_external_case(
        "external databases and no Projects", files, env, profile="deploy/compose/no-projects.yaml", projects_url=None
    )


def _check_external_case(
    label: str,
    files: list[str],
    env: dict[str, str],
    *,
    profile: str | None = None,
    projects_url: str | None = PROJECTS_DATABASE_URL,
    production_url: str = PRODUCTION_DATABASE_URL,
    storage_url: str | None = None,
) -> None:
    workflow = profile is None
    variables = {
        PROJECTS_DATABASE: projects_url or None,
        PRODUCTION_DATABASE: (production_url or None) if workflow else None,
        HOST_HISTORY: EXTERNAL_HOST_HISTORY if workflow else None,
        STORAGE_DATABASE: storage_url,
    }
    selected = {key: value for key, value in env.items() if key not in variables}
    selected.update({key: value for key, value in variables.items() if value is not None})
    config = compose_config([*files, "-f", profile] if profile else files, selected)
    require(
        f"workshop Compose with {label}",
        check_external_database(
            config,
            DATABASE_URL,
            FILAMENT_DATABASE_URL,
            env[SESSION_KEY],
            projects_url=projects_url,
            workflow=workflow,
            storage_url=storage_url,
            production_url=production_url,
        ),
    )


def _check_chart_packages(telemetry: str) -> None:
    run(["helm", "lint", "--strict", CHART, "--kube-version", KUBE_VERSION, "--set", FULL], cwd=ROOT)

    def render(values: str) -> list[object]:
        return helm_template("workshop", CHART, values, kube_version=KUBE_VERSION)

    everything = (
        f"{FULL},providersSecret=identity,projects.storageS3Secret=s3,"
        f"projects.connectorsSecret=connectors,otlpHost={OTLP_HOST}"
    )
    require(
        "workshop chart",
        check_full_chart(
            render(everything),
            (CHART / "Caddyfile").read_text(),
            (CHART / "health.yaml").read_text(),
            telemetry,
            PUBLIC_URL,
            OTLP_HOST,
        ),
    )
    require("workshop chart SQLite databases", check_chart_databases(render(FULL)))
    postgres = frozenset({*WORKSHOP_CHART_DATABASES, *PROJECT_CHART_DATABASES})
    postgres_values = ",".join(f"database.{owner}=postgres" for owner in sorted(postgres))
    require("workshop chart PostgreSQL databases", check_chart_databases(render(f"{FULL},{postgres_values}"), postgres))
    mixed = frozenset({"machines", "filament", "storage"})
    mixed_values = ",".join(f"database.{owner}=postgres" for owner in sorted(mixed))
    require(
        "workshop chart mixed databases",
        check_chart_databases(
            render(f"{FULL},{mixed_values},sqlite.storageClassName=local-disk,sqlite.size=2Gi"),
            mixed,
            storage_class="local-disk",
            size="2Gi",
        ),
    )
    minimal = render(
        f"{VALUES},projects.enabled=false,workflow=false,database.projects=postgres,"
        "database.production=postgres,database.storage=postgres"
    )
    require(
        "workshop chart without Projects",
        check_minimal_chart(minimal) + check_chart_databases(minimal, projects=False, workflow=False),
    )
    core_postgres = postgres - {"production", "storage"}
    core_values = ",".join(f"database.{owner}=postgres" for owner in sorted(core_postgres))
    without_workflow = render(f"{FULL},workflow=false,{core_values}")
    require(
        "workshop chart without the workflow",
        check_chart_without_workflow(without_workflow)
        + check_chart_databases(without_workflow, core_postgres, workflow=False),
    )
    require(
        "workshop chart",
        accepted(
            INVALID,
            lambda setting: helm_refuses("workshop", CHART, f"{FULL},{setting}", kube_version=KUBE_VERSION),
            Rule.ACCEPTED_INVALID,
        ),
    )
    for product in ("prism3d", "machines", "filament", "projects", "production", "storage"):
        values = f"database={product},existingSecret=db"
        run(["helm", "lint", "--strict", CHARTS / "postgres", "--set", values], cwd=ROOT)
        require(f"{product} database chart", check_database_chart(helm_template("local", CHARTS / "postgres", values)))


def check() -> None:
    _check_chart_packages(_check_compose_packages())
    _check_caddy()


def main(argv: Sequence[str]) -> int:
    if argv:
        print("Usage: python3 -m tools.packaging.workshop", file=sys.stderr)
        return 2
    return exit_status(check)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
