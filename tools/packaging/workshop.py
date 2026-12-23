"""Check the workshop's Compose and Helm packaging contract. Validates Caddy in a throwaway container.

No Kubernetes context or running workshop is needed, and none is contacted.
"""

import base64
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
)
from tools.process import ROOT, ToolError, exit_status, run

PUBLIC_URL = "https://workshop.example.org"
OTLP_HOST = "collector.example.org:4318"
DATABASE_URL = "postgres://db.example.org/prism3d"
SANDBOX_DATABASE_URL = "postgres://prism3d@postgres/prism3d"
PROJECT = "workshop-check"
KUBE_VERSION = "1.33.0"
CHART = CHARTS / "prism3d"
VALUES = (
    f"image=printer:alpha,filamentImage=filament:alpha,publicUrl={PUBLIC_URL},"
    "existingSecret=auth,settingsKeySecret=settings"
)
FULL = f"{VALUES},projects.image=projects:alpha,projects.settingsKeySecret=project-settings"
INVALID = (
    "replicas=2",
    "projects.enabled=false",
    "publicUrl=http://insecure.test",
    "otlpHost=https://user@host",
    "mode=standalone",
)
APPS = ("prism3d", "filament", "projects")


class Rule(Enum):
    DATABASE_NETWORK_INTERNAL = "the database network must be internal"
    ONE_LOOPBACK_PORT = "exactly one port may be published, on 127.0.0.1"
    PROXY_PORT = "the proxy must publish its port 8080"
    ONE_PRINTER_SERVICE = "the printer service must run once, under a fixed container name"
    POSTGRES_VOLUME = "Postgres must keep its data in the postgres_data volume"
    POSTGRES_NETWORK = "Postgres must be on the database network only"
    PROXY_NETWORK = "the proxy must be on the default network only"
    SCHEMA_SERVICE = "workshop-schema must run only the migration command in the workshop image"
    SCHEMA_DATABASE = "workshop-schema must receive only the workshop database URL and reach its network"
    SCHEMA_WAITS = "workshop-schema must wait for local Postgres when it is included"
    APP_WAITS_FOR_SCHEMA = "the app must wait only for successful workshop schema completion"
    PROXY_WAITS = "the proxy must wait only for healthy Prism3D"
    COMPOSE_PROBE = "the service must keep its local health check"
    FILAMENT_BUNDLED = "Filament must run in bundled mode"
    APP_PUBLIC_URL = "the app must receive the public URL"
    APP_DATABASE_NETWORK = "the app must be on the database network"
    NO_TELEMETRY = "telemetry must be off unless its overlay is added"
    STAGING_VOLUME = "without the workflow there must be no staging volume"
    PROJECTS_KEPT = "without the workflow Projects must still run"
    STAGING_DIRECTORY = "without the workflow Projects must not get a staging directory"
    WORKFLOW_PROFILE = "the proxy must be told the workflow is off"
    SERVICES = "unexpected set of services"
    VOLUMES = "unexpected set of volumes"
    PROXY_PROFILES = "the proxy must be told Projects and the workflow are off, and nothing else"
    POSTGRES_REMOVED = "an external database must remove the Postgres service"
    POSTGRES_VOLUME_REMOVED = "an external database must remove the Postgres volume"
    APP_DATABASE_URL = "the app must use the external database URL"
    APP_WAITS_FOR_POSTGRES = "the app must not wait for the removed Postgres"
    INGRESS_POLICY = "the chart must ship the checked-in Caddyfile"
    HEALTH_POLICY = "the chart must ship the checked-in health.yaml"
    ONE_REPLICA = "the workshop must run one replica"
    SERVICE_ACCOUNT_TOKEN = "the pod must not mount a service account token"
    SERVICE = "the Service must be ClusterIP, target only the proxy, and publish before ready"
    PROXY_PROBE = "the proxy must be ready on /health"
    PRINTER_CONTAINER = "Prism3D must be a normal server container with its startup probe"
    SCHEMA_INIT = "workshop-schema must be a migration-only init container with only the database Secret key"
    IMAGE = "the container must use the image it was given"
    APP_PROBE = "the app must probe its own listener for readiness"
    APP_DATABASE_SECRET = "the app must read DATABASE_URL from the existing Secret"
    PRINTER_ENVIRONMENT = "the printer service must bind to loopback and read its session key from the Secret"
    FILAMENT_ENVIRONMENT = "Filament must bind to loopback, run bundled and hold no session key"
    PROJECTS_ENVIRONMENT = "Projects must bind to loopback and read storage credentials from its Secret"
    PRINTER_MOUNTS = "the printer service must mount providers and staging read-only"
    PROXY_MOUNTS = "the proxy must mount only the ingress policy"
    TELEMETRY_DESTINATION = "telemetry must receive the OTLP host"
    CONTAINERS = "unexpected set of containers"
    STAGING_MOUNT = "without the workflow the pod must have no staging volume"
    ACCEPTED_INVALID = "the chart accepted a setting it must refuse"
    DATABASE_SERVICE = "the database Service must be headless"
    DATABASE_CLAIM = "the database must keep its data in a claim named data"
    DATABASE_SECRET = "the database chart must not create a Secret"


def _waits_for(service: object, name: str, condition: str) -> bool:
    depends = at(service, "depends_on")
    return (
        keys(depends) == [name]
        and at(depends, name, "condition") == condition
        and at(depends, name, "required") is not False
    )


def _check_compose_startup(found: Findings, services: dict[str, object], database_url: str, sandbox: bool) -> None:
    _check_schema_service(found, services, database_url, sandbox)
    for app in ("prism3d", "filament"):
        found.expect(
            Rule.APP_WAITS_FOR_SCHEMA,
            _waits_for(at(services, app), "workshop-schema", "service_completed_successfully"),
            app,
        )
    found.expect(Rule.PROXY_WAITS, _waits_for(at(services, "proxy"), "prism3d", "service_healthy"))
    health = "http://127.0.0.1:8080/health"
    probes = {
        "prism3d": ["CMD", "curl", "-fsS", health],
        "filament": ["CMD", "curl", "-fsS", "http://127.0.0.1:8080/api/filament/health"],
        "proxy": ["CMD", "wget", "-q", "-O", "/dev/null", health],
    }
    if sandbox:
        probes["postgres"] = ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", "prism3d", "-d", "prism3d"]
    for app, probe in probes.items():
        found.expect(Rule.COMPOSE_PROBE, at(services, app, "healthcheck", "test") == probe, app)


def _check_schema_service(found: Findings, services: dict[str, object], database_url: str, sandbox: bool) -> None:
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
    found.expect(
        Rule.SCHEMA_DATABASE,
        at(schema, "environment") == {"DATABASE_URL": database_url}
        and keys(at(schema, "networks")) == ["database" if sandbox else "default"],
    )
    found.expect(
        Rule.SCHEMA_WAITS,
        _waits_for(schema, "postgres", "service_healthy") if sandbox else not keys(at(schema, "depends_on")),
    )


def check_default(config: object, public_url: str) -> list[Problem]:
    """The default workshop: one loopback port, a private database, bundled Filament."""
    found = Findings()
    services = mapping(at(config, "services"))
    published = [at(port, "host_ip") for service in services.values() for port in sequence(at(service, "ports"))]
    found.expect(Rule.DATABASE_NETWORK_INTERNAL, at(config, "networks", "database", "internal"))
    found.expect(Rule.ONE_LOOPBACK_PORT, published == ["127.0.0.1"])
    found.expect(Rule.PROXY_PORT, at(services, "proxy", "ports", 0, "target") == 8080)
    found.expect(
        Rule.ONE_PRINTER_SERVICE,
        at(services, "prism3d", "scale") == 1 and at(services, "prism3d", "container_name") == f"{PROJECT}-prism3d-1",
    )
    found.expect(Rule.POSTGRES_VOLUME, at(services, "postgres", "volumes", 0, "source") == "postgres_data")
    found.expect(Rule.POSTGRES_NETWORK, keys(at(services, "postgres", "networks")) == ["database"])
    found.expect(Rule.PROXY_NETWORK, keys(at(services, "proxy", "networks")) == ["default"])
    _check_compose_startup(found, services, SANDBOX_DATABASE_URL, sandbox=True)
    found.expect(Rule.FILAMENT_BUNDLED, at(services, "filament", "environment", "FILAMENT_MODE") == "bundled")
    for app in APPS:
        found.expect(Rule.APP_PUBLIC_URL, at(services, app, "environment", "PRISM3D_PUBLIC_URL") == public_url, app)
        found.expect(Rule.APP_DATABASE_NETWORK, "database" in mapping(at(services, app, "networks")), app)
    found.expect(Rule.NO_TELEMETRY, "telemetry" not in services)
    return found.problems


def check_no_workflow(config: object) -> list[Problem]:
    found = Findings()
    found.expect(Rule.STAGING_VOLUME, at(config, "volumes", "project_staging") is None)
    found.expect(Rule.PROJECTS_KEPT, at(config, "services", "projects") is not None)
    found.expect(
        Rule.STAGING_DIRECTORY, at(config, "services", "projects", "environment", "PROJECT_STAGING_DIR") is None
    )
    found.expect(
        Rule.WORKFLOW_PROFILE, at(config, "services", "proxy", "environment", "WORKFLOW_PROFILE") == "without_workflow"
    )
    return found.problems


def check_no_projects(config: object) -> list[Problem]:
    found = Findings()
    found.expect(
        Rule.SERVICES, keys(at(config, "services")) == ["filament", "postgres", "prism3d", "proxy", "workshop-schema"]
    )
    found.expect(Rule.VOLUMES, keys(at(config, "volumes")) == ["postgres_data", "prism3d_settings"])
    found.expect(
        Rule.PROXY_PROFILES,
        at(config, "services", "proxy", "environment")
        == {"PROJECTS_PROFILE": "without_projects", "WORKFLOW_PROFILE": "without_workflow"},
    )
    return found.problems


def check_external_database(config: object, database_url: str) -> list[Problem]:
    found = Findings()
    services = mapping(at(config, "services"))
    found.expect(Rule.POSTGRES_REMOVED, "postgres" not in services)
    found.expect(Rule.POSTGRES_VOLUME_REMOVED, at(config, "volumes", "postgres_data") is None)
    for app in APPS:
        found.expect(Rule.APP_DATABASE_URL, at(services, app, "environment", "DATABASE_URL") == database_url, app)
    found.expect(Rule.APP_WAITS_FOR_POSTGRES, at(services, "projects", "depends_on", "postgres") is None, "projects")
    _check_compose_startup(found, services, database_url, sandbox=False)
    return found.problems


def check_external_database_without_projects(config: object) -> list[Problem]:
    found = Findings()
    found.expect(Rule.SERVICES, keys(at(config, "services")) == ["filament", "prism3d", "proxy", "workshop-schema"])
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


def _check_schema_init(found: Findings, schema: object, apps: dict[str, object]) -> None:
    prism3d = at(apps, "prism3d")
    found.expect(
        Rule.SCHEMA_INIT,
        at(schema, "command") == ["prism3d", "migrate"]
        and at(schema, "image") == at(prism3d, "image")
        and at(schema, "securityContext") == {"runAsUser": 10001, "allowPrivilegeEscalation": False}
        and at(schema, "env") == [at(index(at(prism3d, "env")), "DATABASE_URL")]
        and at(schema, "env", 0, "valueFrom", "secretKeyRef") == {"name": "auth", "key": "DATABASE_URL"}
        and not any(
            at(schema, key)
            for key in ("args", "restartPolicy", "startupProbe", "readinessProbe", "livenessProbe", "volumeMounts")
        )
        and "workshop-schema" not in apps,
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
    _check_helm_startup(found, pod)


def _check_apps(
    found: Findings, containers: dict[str, object], env: dict[str, dict[str, object]], telemetry: str, public_url: str
) -> None:
    """Every container runs its own image, and each app is probed and reads the shared database Secret."""
    images = {
        "prism3d": "printer:alpha",
        "projects": "projects:alpha",
        "filament": "filament:alpha",
        "telemetry": telemetry,
    }
    for name, image in images.items():
        found.expect(Rule.IMAGE, at(containers, name, "image") == image, name)
    probes = {
        "prism3d": "http://127.0.0.1:8082/health",
        "filament": "http://127.0.0.1:8083/api/filament/health",
        "projects": "http://127.0.0.1:8084/health",
    }
    for app, url in probes.items():
        found.expect(Rule.APP_PROBE, at(containers, app, "readinessProbe", "exec", "command") == _probe(url), app)
        found.expect(
            Rule.APP_DATABASE_SECRET,
            at(env.get(app), "DATABASE_URL", "valueFrom", "secretKeyRef") == {"name": "auth", "key": "DATABASE_URL"},
            app,
        )
        found.expect(Rule.APP_PUBLIC_URL, at(env.get(app), "PRISM3D_PUBLIC_URL", "value") == public_url, app)


def _check_environment(
    found: Findings, containers: dict[str, object], env: dict[str, dict[str, object]], otlp_host: str
) -> None:
    """Each app binds its own loopback port and receives only the Secrets and mounts it needs."""
    found.expect(
        Rule.PRINTER_ENVIRONMENT,
        at(env.get("prism3d"), "PRISM3D_BIND", "value") == "127.0.0.1:8082"
        and at(env.get("prism3d"), "PRISM3D_SESSION_KEY", "valueFrom", "secretKeyRef", "name") == "auth",
    )
    found.expect(
        Rule.FILAMENT_ENVIRONMENT,
        at(env.get("filament"), "FILAMENT_BIND", "value") == "127.0.0.1:8083"
        and at(env.get("filament"), "FILAMENT_MODE", "value") == "bundled"
        and at(env.get("filament"), "PRISM3D_SESSION_KEY") is None,
    )
    found.expect(
        Rule.PROJECTS_ENVIRONMENT,
        at(env.get("projects"), "PROJECT_BIND", "value") == "127.0.0.1:8084"
        and at(env.get("projects"), "PROJECT_S3_SECRET_ACCESS_KEY", "valueFrom", "secretKeyRef", "name") == "s3",
    )
    mounts = index(at(containers, "prism3d", "volumeMounts"))
    found.expect(Rule.PRINTER_MOUNTS, at(mounts, "providers", "readOnly") and at(mounts, "staging", "readOnly"))
    found.expect(Rule.PROXY_MOUNTS, field(at(containers, "proxy", "volumeMounts"), "name") == ["ingress"])
    found.expect(Rule.TELEMETRY_DESTINATION, at(env.get("telemetry"), "PRISM3D_OTLP_HOST", "value") == otlp_host)


def check_full_chart(
    rendered: Sequence[object], policy: str, health: str, telemetry: str, public_url: str, otlp_host: str
) -> list[Problem]:
    """The chart with every option on: providers, Projects storage, connectors and telemetry."""
    found = Findings()
    kinds = by_kind(rendered)
    containers = _containers(at(kinds, "StatefulSet", "spec", "template", "spec"))
    env = {name: index(at(container, "env")) for name, container in containers.items()}
    _check_pod(found, kinds, containers, policy, health)
    _check_apps(found, containers, env, telemetry, public_url)
    _check_environment(found, containers, env, otlp_host)
    return found.problems


def check_minimal_chart(rendered: Sequence[object]) -> list[Problem]:
    """The chart with Projects and the workflow off."""
    found = Findings()
    pod = at(by_kind(rendered), "StatefulSet", "spec", "template", "spec")
    proxy = index(at(index(at(pod, "containers")), "proxy", "env"))
    found.expect(Rule.CONTAINERS, field(at(pod, "containers"), "name") == ["prism3d", "filament", "proxy"])
    _check_helm_startup(found, pod)
    found.expect(Rule.VOLUMES, field(at(pod, "volumes"), "name") == ["ingress", "settings"])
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
    found.expect(Rule.CONTAINERS, field(at(pod, "containers"), "name") == ["prism3d", "filament", "projects", "proxy"])
    _check_helm_startup(found, pod)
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


def check() -> None:
    env = environment({"PRISM3D_PUBLIC_URL": PUBLIC_URL, "PRISM3D_OTLP_HOST": OTLP_HOST})

    def compose(*overlays: str) -> object:
        files = [part for overlay in overlays for part in ("-f", overlay)]
        return compose_config(["-p", PROJECT, "-f", "compose.yaml", *files], env)

    require("workshop Compose", check_default(compose(), PUBLIC_URL))
    require("workshop Compose without the workflow", check_no_workflow(compose("compose.no-workflow.yaml")))
    require("workshop Compose without Projects", check_no_projects(compose("compose.no-projects.yaml")))
    telemetry = telemetry_image(compose("compose.telemetry.yaml"))
    env["PRISM3D_DATABASE_URL"] = DATABASE_URL
    env["PRISM3D_SESSION_KEY"] = base64.b64encode(secrets.token_bytes(32)).decode()
    require(
        "workshop Compose with an external database",
        check_external_database(compose("compose.external-db.yaml"), DATABASE_URL),
    )
    require(
        "workshop Compose with an external database and no Projects",
        check_external_database_without_projects(compose("compose.external-db.yaml", "compose.no-projects.yaml")),
    )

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
    for product in ("prism3d", "filament"):
        values = f"database={product},existingSecret=db"
        run(["helm", "lint", "--strict", CHARTS / "postgres", "--set", values], cwd=ROOT)
        require(f"{product} database chart", check_database_chart(helm_template("local", CHARTS / "postgres", values)))
    for profile in ("with", "without"):
        mount = f"type=bind,src={CHART / 'Caddyfile'},dst=/etc/caddy/Caddyfile,readonly"
        profiles = ["-e", f"PROJECTS_PROFILE={profile}_projects", "-e", f"WORKFLOW_PROFILE={profile}_workflow"]
        validate = ["caddy:2-alpine", "caddy", "validate", "--config", "/etc/caddy/Caddyfile"]
        run(["docker", "run", "--rm", "--network", "none", "--mount", mount, *profiles, *validate], cwd=ROOT)


def main(argv: Sequence[str]) -> int:
    if argv:
        print("Usage: python3 -m tools.packaging.workshop", file=sys.stderr)
        return 2
    return exit_status(check)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
