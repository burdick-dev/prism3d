"""Check the workshop's Compose and Helm packaging contract. Validates Caddy in a throwaway container.

No Kubernetes context or running workshop is needed, and none is contacted.
"""

import base64
import json
import secrets
import sys
from collections.abc import Sequence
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
SOCKET_ENV = "PRISM3D_FILAMENT_PROXY_SOCKET"
SESSION_KEY = "PRISM3D_SESSION_KEY"
SETTINGS_KEY_FILE = "PRISM3D_SETTINGS_KEY_FILE"
SANDBOX_DATABASES = {
    "DATABASE_URL": "postgres://prism3d@postgres/prism3d",
    MACHINES_DATABASE: "postgres://machines@machines-postgres/machines",
    FILAMENT_DATABASE: "postgres://filament@filament-postgres/filament",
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
PROJECTS_SERVICES = {"projects", "project-storage-init", "rustfs", "searxng"}
PROJECTS_POSTGRES = "projects-postgres"
PROJECTS_NETWORK = "projects_database"
PROJECTS_STORE = (PROJECTS_NETWORK, "projects_data", "projects")
SANDBOX_SERVICES = {*CORE_SERVICES, *SANDBOX_POSTGRES, *PROJECTS_SERVICES, PROJECTS_POSTGRES}
PROJECT = "workshop-check"
KUBE_VERSION = "1.33.0"
CHART = CHARTS / "prism3d"
VALUES = f"image=printer:alpha,publicUrl={PUBLIC_URL},existingSecret=auth,settingsKeySecret=settings"
FULL = f"{VALUES},projects.image=projects:alpha,projects.settingsKeySecret=project-settings"
INVALID = (
    "replicas=2",
    "projects.enabled=false",
    "publicUrl=http://insecure.test",
    "otlpHost=https://user@host",
    "mode=standalone",
    "filamentImage=filament:alpha",
)


class Rule(Enum):
    DATABASE_NETWORK_INTERNAL = "the database network must be internal"
    ONE_LOOPBACK_PORT = "exactly one port may be published, on 127.0.0.1"
    PROXY_PORT = "the proxy must publish its port 8080"
    ONE_PRINTER_SERVICE = "the printer service must run once, under a fixed container name"
    POSTGRES_VOLUME = "Postgres must keep its data in its own named volume"
    POSTGRES_NETWORK = "Postgres must be on its private database network only"
    POSTGRES_ENVIRONMENT = "local Postgres must initialize the database and user used by its consumers"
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
    APP_DATABASE_SECRET = "the app must read its database URL from the existing Secret"
    PRINTER_ENVIRONMENT = "Prism3D must bind to loopback and read its session key from the Secret"
    SETTINGS_KEY = "Prism3D must read the settings encryption key from its private mount"
    PROJECTS_ENVIRONMENT = "Projects must bind to loopback and read storage credentials from its Secret"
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
    found: Findings, services: dict[str, object], databases: dict[str, str], sandbox: bool
) -> None:
    _check_schema_service(found, services, databases, sandbox)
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
    if sandbox:
        for service, (_, _, db) in _local_postgres(bool(databases.get(PRODUCTION_DATABASE))).items():
            probes[service] = ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", db, "-d", db]
    for app, probe in probes.items():
        found.expect(Rule.COMPOSE_PROBE, at(services, app, "healthcheck", "test") == probe, app)


def _check_schema_service(
    found: Findings, services: dict[str, object], databases: dict[str, str], sandbox: bool
) -> None:
    schema = at(services, "workshop-schema")
    one_shot = {
        "entrypoint": ["prism3d", "migrate"],
        "command": None,
        "restart": "no",
    }
    found.expect(
        Rule.SCHEMA_SERVICE,
        at(schema, "build") == at(services, "prism3d", "build")
        and at(schema, "build", "target") == "prism3d"
        and {key: at(schema, key) for key in one_shot} == one_shot
        and not any(at(schema, key) for key in ("ports", "healthcheck", "volumes")),
    )
    postgres = _local_postgres(bool(databases.get(PRODUCTION_DATABASE))) if sandbox else {}
    found.expect(
        Rule.SCHEMA_DATABASE,
        at(schema, "environment") == databases
        and keys(at(schema, "networks"))
        == (sorted(network for network, _, _ in postgres.values()) if sandbox else ["default"]),
    )
    found.expect(
        Rule.SCHEMA_WAITS,
        _waits_for(schema, dict.fromkeys(postgres, "service_healthy")),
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
    found: Findings, config: object, databases: dict[str, str], session_key: str, *, sandbox: bool
) -> None:
    services = mapping(at(config, "services"))
    _check_compose_startup(found, services, databases, sandbox)
    _check_compose_ingress(found, config, services)
    expected = {**databases, SESSION_KEY: session_key, SETTINGS_KEY_FILE: "/var/lib/prism3d/settings/key"}
    found.expect(Rule.COMPOSE_APP_ENV, all(at(services, "prism3d", "environment", k) == v for k, v in expected.items()))
    found.expect(Rule.SOCKET_PATH, at(services, "prism3d", "environment", SOCKET_ENV) == SOCKET)
    for name, service in services.items():
        if name == "workshop-schema":  # Already checked against its exact environment.
            continue
        forbidden = LEGACY_FILAMENT_ENV if name == "prism3d" else PRIVATE_ENV | LEGACY_FILAMENT_ENV
        found.expect(Rule.PRIVATE_ENVIRONMENT, not forbidden.intersection(keys(at(service, "environment"))), name)


def _local_postgres(workflow: bool) -> dict[str, tuple[str, str, str]]:
    return {name: data for name, data in SANDBOX_POSTGRES.items() if workflow or name != PRODUCTION_POSTGRES}


def _workflow_settings(url: str, history: str, enabled: bool) -> dict[str, str]:
    if enabled:
        return {"WORKFLOW_PROFILE": "with_workflow", PRODUCTION_DATABASE: url, HOST_HISTORY: history}
    return {"WORKFLOW_PROFILE": "without_workflow", PRODUCTION_DATABASE: "", HOST_HISTORY: ""}


def _check_sandbox_databases(found: Findings, config: object, *, projects: bool, workflow: bool) -> None:
    stores = _local_postgres(workflow)
    if projects:
        stores[PROJECTS_POSTGRES] = PROJECTS_STORE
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
        if name != PROJECTS_POSTGRES:
            found.expect(
                Rule.APP_DATABASE_NETWORK, network in keys(at(config, "services", "prism3d", "networks")), network
            )


def _check_projects_database(found: Findings, config: object, url: str, *, sandbox: bool) -> None:
    services = mapping(at(config, "services"))
    projects = at(services, "projects")
    if projects is None:
        return  # The service-set check already reports an omitted Projects service.
    networks = {"default", "project_storage"}
    expected_peers: set[str] = set()
    gates: dict[str, str] = {}
    if sandbox:
        networks.add(PROJECTS_NETWORK)
        expected_peers.update(("projects", PROJECTS_POSTGRES))
        gates[PROJECTS_POSTGRES] = "service_healthy"
    peers = {name for name, service in services.items() if PROJECTS_NETWORK in keys(at(service, "networks"))}
    found.expect(
        Rule.APP_DATABASE_NETWORK,
        set(keys(at(projects, "networks"))) == networks and peers == expected_peers,
        "projects",
    )
    found.expect(Rule.APP_DATABASE_URL, at(projects, "environment", "DATABASE_URL") == url, "projects")
    dependencies = mapping(at(projects, "depends_on"))
    storage = dependencies.pop("project-storage-init", None)
    found.expect(
        Rule.PROJECTS_STARTUP,
        storage == {"condition": "service_completed_successfully", "required": False}
        and _waits_for({"depends_on": dependencies}, gates),
    )


def _sandbox_workshop(config: object, services: set[str]) -> Findings:
    found = Findings()
    found.expect(Rule.SERVICES, keys(at(config, "services")) == sorted(services))
    workflow = PRODUCTION_POSTGRES in services
    projects = PROJECTS_POSTGRES in services
    _check_sandbox_databases(found, config, projects=projects, workflow=workflow)
    expected = {**SANDBOX_DATABASES, **_workflow_settings(SANDBOX_PRODUCTION_URL, SANDBOX_HOST_HISTORY, workflow)}
    _check_compose_workshop(found, config, expected, "", sandbox=True)
    if not workflow:
        found.expect(Rule.POSTGRES_VOLUME_REMOVED, at(config, "volumes", "production_data") is None, "production_data")
        found.expect(Rule.APP_DATABASE_NETWORK, "production_database" not in keys(at(config, "networks")), "production")
    if projects:
        _check_projects_database(found, config, "postgres://projects@projects-postgres/projects", sandbox=True)
    return found


def check_default(config: object, public_url: str) -> list[Problem]:
    """The default workshop: one loopback port and private owner databases."""
    found = _sandbox_workshop(config, SANDBOX_SERVICES)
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


def check_no_workflow(config: object, *, search: bool = True) -> list[Problem]:
    omitted = {PRODUCTION_POSTGRES} if search else {PRODUCTION_POSTGRES, "searxng"}
    found = _sandbox_workshop(config, SANDBOX_SERVICES - omitted)
    found.expect(Rule.STAGING_VOLUME, at(config, "volumes", "project_staging") is None)
    found.expect(Rule.PROJECTS_KEPT, at(config, "services", "projects") is not None)
    found.expect(
        Rule.STAGING_DIRECTORY, at(config, "services", "projects", "environment", "PROJECT_STAGING_DIR") in (None, "")
    )
    found.expect(
        Rule.WORKFLOW_PROFILE, at(config, "services", "proxy", "environment", "WORKFLOW_PROFILE") == "without_workflow"
    )
    return found.problems


def check_no_projects(config: object) -> list[Problem]:
    found = _sandbox_workshop(config, CORE_SERVICES | _local_postgres(False).keys())
    _check_no_projects_compose(found, config, sandbox=True)
    return found.problems


def _check_no_projects_compose(found: Findings, config: object, *, sandbox: bool) -> None:
    volumes = {"prism3d_settings", "workshop_ingress"}
    if sandbox:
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
) -> list[Problem]:
    found = Findings()
    services = mapping(at(config, "services"))
    for name, (_, volume, _) in {**SANDBOX_POSTGRES, PROJECTS_POSTGRES: PROJECTS_STORE}.items():
        found.expect(Rule.POSTGRES_REMOVED, name not in services, name)
        found.expect(Rule.POSTGRES_VOLUME_REMOVED, at(config, "volumes", volume) is None, volume)
    found.expect(
        Rule.SERVICES, sorted(services) == sorted(CORE_SERVICES | (PROJECTS_SERVICES if projects_url else set()))
    )
    found.expect(
        Rule.APP_DATABASE_NETWORK,
        keys(at(services, "prism3d", "networks")) == ["default"]
        and not {network for network, _, _ in (*SANDBOX_POSTGRES.values(), PROJECTS_STORE)}.intersection(
            keys(at(config, "networks"))
        ),
        "prism3d",
    )
    if projects_url is not None:
        _check_projects_database(found, config, projects_url, sandbox=False)
    else:
        _check_no_projects_compose(found, config, sandbox=False)
    _check_compose_workshop(
        found,
        config,
        {
            "DATABASE_URL": database_url,
            MACHINES_DATABASE: MACHINES_DATABASE_URL,
            FILAMENT_DATABASE: filament_database_url,
            **_workflow_settings(PRODUCTION_DATABASE_URL, EXTERNAL_HOST_HISTORY, workflow),
        },
        session_key,
        sandbox=False,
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


def _auth_secret(key: str) -> dict[str, object]:
    return {"name": key, "valueFrom": {"secretKeyRef": {"name": "auth", "key": key}}}


def _check_helm_startup(found: Findings, pod: object, workflow: bool) -> None:
    init = index(at(pod, "initContainers"))
    apps = _containers(pod)
    _check_schema_init(found, at(init, "workshop-schema"), apps, workflow)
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
        env.update({name: _auth_secret(name) for name in (PRODUCTION_DATABASE, HOST_HISTORY)})
    return env


def _check_schema_init(found: Findings, schema: object, apps: dict[str, object], workflow: bool) -> None:
    prism3d = at(apps, "prism3d")
    env: list[object] = [_auth_secret(key) for key in ("DATABASE_URL", MACHINES_DATABASE, FILAMENT_DATABASE)]
    env.extend(_helm_workflow(workflow).values())
    found.expect(
        Rule.SCHEMA_INIT,
        at(schema, "command") == ["prism3d", "migrate"]
        and at(schema, "image") == at(prism3d, "image")
        and at(schema, "securityContext") == {"runAsUser": 10001, "allowPrivilegeEscalation": False}
        and sorted(sequence(at(schema, "env")), key=lambda var: str(at(var, "name")))
        == sorted(env, key=lambda var: str(at(var, "name")))
        and not at(schema, "envFrom")
        and not any(
            at(schema, key)
            for key in ("args", "restartPolicy", "startupProbe", "readinessProbe", "livenessProbe", "volumeMounts")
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
    for key in ("DATABASE_URL", MACHINES_DATABASE, FILAMENT_DATABASE):
        found.expect(Rule.APP_DATABASE_SECRET, at(prism3d, key) == _auth_secret(key), key)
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
    _check_helm_startup(found, pod, workflow)
    _check_helm_ingress(found, pod)
    _check_helm_identity(found, at(_containers(pod), "prism3d"), at(pod, "volumes"))
    env = index(at(_containers(pod), "prism3d", "env"))
    found.expect(
        Rule.WORKFLOW_PROFILE,
        {name: env[name] for name in ("WORKFLOW_PROFILE", PRODUCTION_DATABASE, HOST_HISTORY) if name in env}
        == _helm_workflow(workflow),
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
    found.expect(
        Rule.APP_DATABASE_SECRET,
        at(env.get("projects"), "DATABASE_URL", "valueFrom", "secretKeyRef")
        == {"name": "auth", "key": PROJECTS_DATABASE},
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
        at(env.get("projects"), "PROJECT_BIND", "value") == "127.0.0.1:8084"
        and at(env.get("projects"), "PROJECT_S3_SECRET_ACCESS_KEY", "valueFrom", "secretKeyRef", "name") == "s3",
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
    found.expect(Rule.VOLUMES, field(at(pod, "volumes"), "name") == ["ingress", "workshop-ingress", "settings"])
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

    require("workshop Compose", check_default(compose(), PUBLIC_URL))
    require("workshop Compose without the workflow", check_no_workflow(compose("deploy/compose/no-workflow.yaml")))
    require(
        "workshop Compose without search or workflow",
        check_no_workflow(compose("deploy/compose/no-searxng.yaml", "deploy/compose/no-workflow.yaml"), search=False),
    )
    require("workshop Compose without Projects", check_no_projects(compose("deploy/compose/no-projects.yaml")))
    telemetry_config = compose("deploy/compose/telemetry.yaml")
    require("workshop Compose with telemetry", check_telemetry_overlay(telemetry_config))
    telemetry = telemetry_image(telemetry_config)
    require(
        "workshop Compose with Tailscale",
        _sandbox_workshop(compose("deploy/compose/tailscale.yaml"), SANDBOX_SERVICES | {"tailscale"}).problems,
    )
    env["PRISM3D_DATABASE_URL"] = DATABASE_URL
    env[MACHINES_DATABASE] = MACHINES_DATABASE_URL
    env[FILAMENT_DATABASE] = FILAMENT_DATABASE_URL
    env[PRODUCTION_DATABASE] = PRODUCTION_DATABASE_URL
    env[HOST_HISTORY] = EXTERNAL_HOST_HISTORY
    env[PROJECTS_DATABASE] = PROJECTS_DATABASE_URL
    session_key = base64.b64encode(secrets.token_bytes(32)).decode()
    env[SESSION_KEY] = session_key
    external = "deploy/compose/external-db.yaml"
    command = [
        "docker",
        "compose",
        "--env-file",
        "/dev/null",
        "-f",
        "compose.yaml",
        "-f",
        external,
        "config",
        "--quiet",
    ]
    for key in ("PRISM3D_DATABASE_URL", MACHINES_DATABASE, FILAMENT_DATABASE):
        require(
            "external workshop",
            [Problem(Rule.MISSING_DATABASE_URL, key)] if succeeds(command, {**env, key: ""}) else [],
        )
    require(
        "workshop Compose with an external database",
        check_external_database(
            compose(external),
            DATABASE_URL,
            FILAMENT_DATABASE_URL,
            session_key,
            projects_url=PROJECTS_DATABASE_URL,
            workflow=True,
        ),
    )
    del env[PRODUCTION_DATABASE], env[HOST_HISTORY]
    require(
        "workshop Compose with external databases and no workflow",
        check_external_database(
            compose(external, "deploy/compose/no-workflow.yaml"),
            DATABASE_URL,
            FILAMENT_DATABASE_URL,
            session_key,
            projects_url=PROJECTS_DATABASE_URL,
            workflow=False,
        ),
    )
    del env[PROJECTS_DATABASE]
    require(
        "workshop Compose with an external database and no Projects",
        check_external_database(
            compose(external, "deploy/compose/no-projects.yaml"),
            DATABASE_URL,
            FILAMENT_DATABASE_URL,
            session_key,
            projects_url=None,
            workflow=False,
        ),
    )
    return telemetry


def _check_chart_packages(telemetry: str) -> None:
    run(["helm", "lint", "--strict", CHART, "--kube-version", KUBE_VERSION, "--set", FULL], cwd=ROOT)

    def render(values: str) -> list[object]:
        return helm_template("workshop", CHART, values, kube_version=KUBE_VERSION)

    everything = (
        f"{FULL},providersSecret=identity,projects.storageSecret=s3,"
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
    require(
        "workshop chart without Projects",
        check_minimal_chart(render(f"{VALUES},projects.enabled=false,workflow=false")),
    )
    require("workshop chart without the workflow", check_chart_without_workflow(render(f"{FULL},workflow=false")))
    require(
        "workshop chart",
        accepted(
            INVALID,
            lambda setting: helm_refuses("workshop", CHART, f"{FULL},{setting}", kube_version=KUBE_VERSION),
            Rule.ACCEPTED_INVALID,
        ),
    )
    for product in ("prism3d", "filament", "projects", "production"):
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
