import unittest

from tools.packaging.checks import Problem
from tools.packaging.tests.mutate import added, changed, without
from tools.packaging.workshop import (
    SQLITE_PATHS,
    Rule,
    check_caddy_filament,
    check_chart_databases,
    check_chart_without_workflow,
    check_database_chart,
    check_default,
    check_external_database,
    check_full_chart,
    check_minimal_chart,
    check_no_projects,
    check_no_workflow,
    check_telemetry_overlay,
    telemetry_image,
)
from tools.process import ToolError

URL = "https://workshop.example.org"
DATABASE = "postgres://db.example.org/prism3d"
LOCAL_DATABASE = "postgres://prism3d@postgres/prism3d"
LOCAL_MACHINES_DATABASE = "postgres://machines@machines-postgres/machines"
MACHINES_DATABASE = "postgres://machines-db.example.org/machines"
LOCAL_FILAMENT_DATABASE = "postgres://filament@filament-postgres/filament"
FILAMENT_DATABASE = "postgres://filament-db.example.org/filament"
LOCAL_PROJECTS_DATABASE = "postgres://projects@projects-postgres/projects"
LOCAL_STORAGE_DATABASE = "postgres://storage@storage-postgres/storage"
PROJECTS_DATABASE = "postgres://projects-db.example.org/projects"
SESSION = "test-workshop-session-key"
OTLP = "collector.example.org:4318"
COLLECTOR = "otel/collector:1"


def database_mount(source: str = "prism3d_database", directory: str = "/var/lib/prism3d/database") -> dict[str, object]:
    return {"type": "volume", "source": source, "target": directory}


def socket_mount(*, read_only: bool = False) -> dict[str, object]:
    mount: dict[str, object] = {"type": "volume", "source": "workshop_ingress", "target": "/run/prism3d/ingress"}
    if read_only:
        mount["read_only"] = True
    return mount


def compose_proxy(healthy: str, *, projects: bool, workflow: bool) -> dict[str, object]:
    env = {"XDG_DATA_HOME": "/tmp", "XDG_CONFIG_HOME": "/tmp"}
    if not projects:
        env["PROJECTS_PROFILE"] = "without_projects"
    if not workflow:
        env["WORKFLOW_PROFILE"] = "without_workflow"
    return {
        "ports": [{"host_ip": "127.0.0.1", "target": 8080}],
        "networks": {"default": None},
        "depends_on": {"prism3d": {"condition": "service_healthy"}},
        "healthcheck": {"test": ["CMD", "wget", "-q", "-O", "/dev/null", healthy]},
        "environment": env,
        "user": "10001:10001",
        "volumes": [socket_mount(read_only=True)],
    }


def schema_job(db_env: dict[str, str], networks: dict[str, object], *, external: bool) -> dict[str, object]:
    depends_on = {
        service: {"condition": "service_healthy"} for service in ("postgres", "machines-postgres", "filament-postgres")
    }
    if "production_database" in networks:
        depends_on["production-postgres"] = {"condition": "service_healthy"}
    connectivity: dict[str, object] = {"networks": {"default": None} if external else dict.fromkeys(networks)}
    if not external and not networks:
        connectivity = {"network_mode": "none"}
    return {
        "build": {"target": "prism3d"},
        "entrypoint": ["prism3d", "migrate"],
        "environment": db_env.copy(),
        **connectivity,
        "depends_on": depends_on if networks else {},
        "volumes": [database_mount()],
        "restart": "no",
    }


def production_settings(*, external: bool, postgres: bool, workflow: bool) -> dict[str, str]:
    if not workflow:
        return {
            "WORKFLOW_PROFILE": "without_workflow",
            "PRISM3D_PRODUCTION_DATABASE_URL": "",
            "PRISM3D_HOST_GRANT_HISTORY": "",
        }
    result = {
        "WORKFLOW_PROFILE": "with_workflow",
        "PRISM3D_HOST_GRANT_HISTORY": (
            "50538d0c-6696-4b3a-865d-85e5d93a5208" if external else "805d3506-d941-42e7-9d10-472bf1fd9f44"
        ),
    }
    if external or postgres:
        result["PRISM3D_PRODUCTION_DATABASE_URL"] = (
            "postgres://production-db.example.org/production"
            if external
            else "postgres://production@production-postgres/production"
        )
    return result


def local_database_fixtures(workflow: bool) -> dict[str, tuple[str, str, str]]:
    topology = {
        "postgres": ("database", "postgres_data", "prism3d"),
        "machines-postgres": ("machines_database", "machines_data", "machines"),
        "filament-postgres": ("filament_database", "filament_data", "filament"),
    }
    if workflow:
        topology["production-postgres"] = ("production_database", "production_data", "production")
    return topology


def project_service(*, external: bool, postgres: bool, mixed: bool) -> dict[str, object]:
    dependencies = {}
    networks = {"default": None}
    env = {"PRISM3D_PUBLIC_URL": URL, "PROJECT_STORAGE_DATA_DIR": "/var/lib/project-storage"}
    if external:
        env["DATABASE_URL"] = PROJECTS_DATABASE
    if postgres:
        env["DATABASE_URL"] = LOCAL_PROJECTS_DATABASE
        networks["projects_database"] = None
        dependencies["projects-postgres"] = {"condition": "service_healthy"}
    if postgres or mixed:
        env["PRISM3D_STORAGE_DATABASE_URL"] = LOCAL_STORAGE_DATABASE
        networks["storage_database"] = None
        dependencies["storage-postgres"] = {"condition": "service_healthy"}
    return {
        "environment": env,
        "networks": networks,
        "depends_on": dependencies,
        "volumes": [database_mount("projects_storage", "/var/lib/project-storage")],
    }


def default(
    *, external: bool = False, projects: bool = True, workflow: bool = True, postgres: bool = False, mixed: bool = False
) -> dict[str, object]:
    healthy = "http://127.0.0.1:8080/health"
    db_env = SQLITE_PATHS | production_settings(external=external, postgres=postgres, workflow=workflow)
    if external or postgres:
        db_env |= {
            "DATABASE_URL": DATABASE if external else LOCAL_DATABASE,
            "PRISM3D_MACHINES_DATABASE_URL": MACHINES_DATABASE if external else LOCAL_MACHINES_DATABASE,
            "PRISM3D_FILAMENT_DATABASE_URL": FILAMENT_DATABASE if external else LOCAL_FILAMENT_DATABASE,
        }
    stores = local_database_fixtures(workflow) if postgres else {}
    networks: dict[str, object] = {network: {"internal": True} for network, _, _ in stores.values()}
    volumes: dict[str, object] = {
        "prism3d_database": {},
        "prism3d_settings": {},
        "workshop_ingress": {
            "driver": "local",
            "driver_opts": {"device": "tmpfs", "type": "tmpfs", "o": "uid=10001,gid=10001,mode=0700,size=1m"},
        },
    }
    if workflow:
        volumes["project_staging"] = {}
    prism3d: dict[str, object] = {
        "scale": 1,
        "container_name": "workshop-check-prism3d-1",
        "build": {"target": "prism3d"},
        "depends_on": {"workshop-schema": {"condition": "service_completed_successfully", "required": True}},
        "healthcheck": {
            "test": ["CMD", "curl", "-fsS", "--fail-early", healthy, "http://127.0.0.1:8080/api/filament/health"]
        },
        "environment": {
            **db_env,
            "PRISM3D_PUBLIC_URL": URL,
            "PRISM3D_SESSION_KEY": SESSION if external else "",
            "PRISM3D_FILAMENT_PROXY_SOCKET": "/run/prism3d/ingress/workshop.sock",
            "PRISM3D_SETTINGS_KEY_FILE": "/var/lib/prism3d/settings/key",
        },
        "networks": {"default": None, **dict.fromkeys(networks)},
        "volumes": [socket_mount(), database_mount()],
    }
    services = {
        "proxy": compose_proxy(healthy, projects=projects, workflow=workflow),
        "prism3d": prism3d,
        "workshop-schema": schema_job(db_env, networks, external=external),
    }
    if projects:
        volumes["projects_storage"] = {}
        if postgres:
            networks["projects_database"] = {"internal": True}
            volumes["projects_data"] = {}
            services["projects-postgres"] = postgres_service("projects_database", "projects_data", "projects")
        if postgres or mixed:
            networks["storage_database"] = {"internal": True}
            volumes["storage_data"] = {}
            services["storage-postgres"] = postgres_service("storage_database", "storage_data", "storage")
        services.update(
            projects=project_service(external=external, postgres=postgres, mixed=mixed),
            searxng={},
        )
    for name, (network, volume, database) in stores.items():
        volumes[volume] = {}
        services[name] = postgres_service(network, volume, database)
    return {"networks": networks, "volumes": volumes, "services": services}


def postgres_service(network: str, volume: str, db: str) -> dict[str, object]:
    return {
        "volumes": [{"source": volume, "target": "/var/lib/postgresql/data"}],
        "networks": {network: None},
        "environment": {"POSTGRES_DB": db, "POSTGRES_USER": db},
        "healthcheck": {"test": ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", db, "-d", db]},
    }


class DefaultWorkshop(unittest.TestCase):
    def test_the_package_as_shipped_has_no_problem(self) -> None:
        self.assertEqual(check_default(default(), URL), [])

    def test_each_departure_from_the_default_package_is_named(self) -> None:
        valid = default()
        open_port = {"host_ip": "0.0.0.0", "target": 5432}
        cases: list[tuple[Problem, object]] = [
            (
                Problem(Rule.SCHEMA_DATABASE),
                changed(valid, "services", "workshop-schema", "environment", "DATABASE_URL", to=LOCAL_DATABASE),
            ),
            (
                Problem(Rule.COMPOSE_APP_ENV),
                changed(valid, "services", "prism3d", "environment", "DATABASE_URL", to=LOCAL_DATABASE),
            ),
            (
                Problem(Rule.APP_DATABASE_URL, "storage"),
                changed(valid, "services", "projects", "environment", "PRISM3D_STORAGE_DATABASE_URL", to=""),
            ),
            (
                Problem(Rule.SQLITE_VOLUME, "prism3d_database"),
                changed(valid, "volumes", "prism3d_database", "driver_opts", to={"type": "nfs"}),
            ),
            (
                Problem(Rule.SQLITE_VOLUME, "workshop-schema"),
                changed(valid, "services", "workshop-schema", "volumes", 0, "read_only", to=True),
            ),
            (Problem(Rule.ONE_LOOPBACK_PORT), changed(valid, "services", "prism3d", "ports", to=[open_port])),
            (Problem(Rule.PROXY_PORT), changed(valid, "services", "proxy", "ports", 0, "target", to=80)),
            (Problem(Rule.ONE_PRINTER_SERVICE), changed(valid, "services", "prism3d", "scale", to=2)),
            (Problem(Rule.ONE_PRINTER_SERVICE), without(valid, "services", "prism3d", "container_name")),
            (Problem(Rule.PROXY_NETWORK), changed(valid, "services", "proxy", "networks", "database", to=None)),
            (
                Problem(Rule.PRIVATE_ENVIRONMENT, "prism3d"),
                changed(valid, "services", "prism3d", "environment", "FILAMENT_MODE", to="standalone"),
            ),
            (
                Problem(Rule.APP_PUBLIC_URL, "projects"),
                changed(valid, "services", "projects", "environment", "PRISM3D_PUBLIC_URL", to="http://localhost"),
            ),
        ]
        for problem, config in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check_default(config, URL), [problem])

    def test_mounted_filament_and_host_wait_for_completed_schema_not_app_health(self) -> None:
        valid = default()
        path = ("services", "prism3d", "depends_on", "workshop-schema")
        cases = (
            without(valid, *path),
            changed(valid, *path, "condition", to="service_started"),
            changed(valid, *path, "required", to=False),
            changed(valid, *path[:3], "proxy", to={"condition": "service_healthy"}),
        )
        for config in cases:
            with self.subTest(config=config):
                self.assertEqual(check_default(config, URL), [Problem(Rule.APP_WAITS_FOR_SCHEMA, "prism3d")])

    def test_projects_waits_for_its_database_not_for_the_workshop(self) -> None:
        valid = default(postgres=True)
        path = ("services", "projects", "depends_on")
        for config in (
            changed(valid, *path, "project-storage-init", to={"condition": "service_completed_successfully"}),
            changed(valid, *path, "workshop-schema", to={"condition": "service_completed_successfully"}),
            without(valid, *path, "projects-postgres"),
            changed(valid, *path, "prism3d", to={"condition": "service_healthy"}),
        ):
            with self.subTest(config=config):
                self.assertEqual(check_default(config, URL, postgres=True), [Problem(Rule.PROJECTS_STARTUP)])

    def test_projects_postgres_is_private_to_projects(self) -> None:
        valid = default(postgres=True)
        for config in (
            changed(valid, "services", "projects", "networks", "database", to=None),
            changed(valid, "services", "prism3d", "networks", "projects_database", to=None),
        ):
            with self.subTest(config=config):
                self.assertEqual(
                    check_default(config, URL, postgres=True), [Problem(Rule.APP_DATABASE_NETWORK, "projects")]
                )

    def test_mixed_workshop_only_provisions_postgres_for_storage(self) -> None:
        valid = default(mixed=True)
        self.assertEqual(check_default(valid, URL, storage_postgres=True), [])
        wrong_owner = changed(valid, "services", "projects", "environment", "DATABASE_URL", to=LOCAL_STORAGE_DATABASE)
        self.assertEqual(
            check_default(wrong_owner, URL, storage_postgres=True), [Problem(Rule.APP_DATABASE_URL, "projects")]
        )

    def test_schema_is_one_shot_after_postgres_and_proxy_waits_for_the_server(self) -> None:
        valid = default(postgres=True)
        schema = ("services", "workshop-schema")
        cases = (
            (Rule.SCHEMA_SERVICE, changed(valid, *schema, "entrypoint", to=["prism3d"])),
            (Rule.SCHEMA_SERVICE, changed(valid, *schema, "restart", to="on-failure")),
            (Rule.SCHEMA_DATABASE, changed(valid, *schema, "environment", "PRISM3D_SESSION_KEY", to="test")),
            (Rule.SCHEMA_WAITS, without(valid, *schema, "depends_on", "filament-postgres")),
            (
                Rule.PROXY_WAITS,
                changed(valid, "services", "proxy", "depends_on", "prism3d", "condition", to="service_started"),
            ),
        )
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(check_default(config, URL, postgres=True), [Problem(rule)])
        self.assertEqual(
            check_default(without(valid, "services", "proxy", "healthcheck"), URL, postgres=True),
            [Problem(Rule.COMPOSE_PROBE, "proxy")],
        )

    def test_filament_requires_its_own_ready_postgres_and_both_tcp_health_paths(self) -> None:
        valid = default(postgres=True)
        self.assertEqual(check_default(valid, URL, postgres=True), [])
        cases = (
            (
                Problem(Rule.DATABASE_NETWORK_INTERNAL, "filament_database"),
                changed(valid, "networks", "filament_database", "internal", to=False),
            ),
            (
                Problem(Rule.POSTGRES_NETWORK, "filament-postgres"),
                changed(valid, "services", "filament-postgres", "networks", "default", to=None),
            ),
            (
                Problem(Rule.APP_DATABASE_NETWORK, "filament_database"),
                without(valid, "services", "prism3d", "networks", "filament_database"),
            ),
            (
                Problem(Rule.POSTGRES_VOLUME, "filament-postgres"),
                changed(valid, "services", "filament-postgres", "volumes", 0, "source", to="postgres_data"),
            ),
            (
                Problem(Rule.POSTGRES_ENVIRONMENT, "filament-postgres"),
                changed(valid, "services", "filament-postgres", "environment", "POSTGRES_DB", to="prism3d"),
            ),
            (
                Problem(Rule.SCHEMA_DATABASE),
                without(valid, "services", "workshop-schema", "environment", "PRISM3D_FILAMENT_DATABASE_URL"),
            ),
            (
                Problem(Rule.COMPOSE_PROBE, "filament-postgres"),
                changed(valid, "services", "filament-postgres", "healthcheck", "test", -1, to="prism3d"),
            ),
            (
                Problem(Rule.COMPOSE_PROBE, "prism3d"),
                without(valid, "services", "prism3d", "healthcheck", "test", -1),
            ),
            (
                Problem(Rule.COMPOSE_PROBE, "prism3d"),
                without(valid, "services", "prism3d", "healthcheck", "test", 3),
            ),
        )
        for problem, config in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check_default(config, URL, postgres=True), [problem])

    def test_only_prism3d_and_the_read_only_proxy_get_the_private_socket(self) -> None:
        valid = default()
        cases = (
            (
                Problem(Rule.SOCKET_VOLUME),
                changed(
                    valid,
                    "volumes",
                    "workshop_ingress",
                    "driver_opts",
                    "o",
                    to="uid=10001,gid=10001,mode=0777,size=1m",
                ),
            ),
            (Problem(Rule.SOCKET_MOUNTS, "proxy"), without(valid, "services", "proxy", "volumes", 0, "read_only")),
            (
                Problem(Rule.SOCKET_MOUNTS, "projects"),
                added(valid, "services", "projects", "volumes", item=socket_mount()),
            ),
            (
                Problem(Rule.SOCKET_MOUNTS, "projects"),
                changed(valid, "services", "projects", "volumes_from", to=["prism3d:ro"]),
            ),
            (
                Problem(Rule.PRIVATE_ENVIRONMENT, "proxy"),
                changed(
                    valid,
                    "services",
                    "proxy",
                    "environment",
                    "PRISM3D_FILAMENT_PROXY_SOCKET",
                    to="/run/prism3d/ingress/workshop.sock",
                ),
            ),
            (
                Problem(Rule.PRIVATE_ENVIRONMENT, "searxng"),
                changed(
                    valid,
                    "services",
                    "searxng",
                    "environment",
                    to={"PRISM3D_FILAMENT_DATABASE_URL": LOCAL_FILAMENT_DATABASE},
                ),
            ),
            (Problem(Rule.PROXY_RUNTIME), changed(valid, "services", "proxy", "user", to="0:0")),
            (
                Problem(Rule.SOCKET_PATH),
                without(valid, "services", "prism3d", "environment", "PRISM3D_FILAMENT_PROXY_SOCKET"),
            ),
        )
        for problem, config in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check_default(config, URL), [problem])


class WorkshopOverlays(unittest.TestCase):
    def test_turning_the_workflow_off_removes_staging_and_tells_the_proxy(self) -> None:
        valid = default(workflow=False)
        self.assertEqual(check_no_workflow(valid), [])
        cases: list[tuple[Rule, object]] = [
            (Rule.STAGING_VOLUME, changed(valid, "volumes", "project_staging", to={})),
            (
                Rule.STAGING_DIRECTORY,
                changed(valid, "services", "projects", "environment", "PROJECT_STAGING_DIR", to="/s"),
            ),
            (
                Rule.WORKFLOW_PROFILE,
                changed(valid, "services", "proxy", "environment", "WORKFLOW_PROFILE", to="with_workflow"),
            ),
        ]
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(check_no_workflow(config), [Problem(rule)])

    def test_turning_the_workflow_off_must_not_remove_projects(self) -> None:
        self.assertEqual(
            check_no_workflow(without(default(workflow=False), "services", "projects")),
            [Problem(Rule.SERVICES), Problem(Rule.PROJECTS_KEPT)],
        )

    def test_turning_projects_off_leaves_only_the_core_services_and_volumes(self) -> None:
        valid = default(projects=False, workflow=False)
        self.assertEqual(check_no_projects(valid), [])
        cases: list[tuple[Rule, object]] = [
            (Rule.SERVICES, changed(valid, "services", "filament", to={})),
            (Rule.VOLUMES, changed(valid, "volumes", "projects_storage", to={})),
            (Rule.PROXY_PROFILES, changed(valid, "services", "proxy", "environment", "EXTRA", to="1")),
        ]
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(check_no_projects(config), [Problem(rule)])

    def test_disabling_projects_or_workflow_keeps_the_prism3d_socket(self) -> None:
        for projects, check in ((True, check_no_workflow), (False, check_no_projects)):
            with self.subTest(projects=projects):
                missing = without(default(projects=projects, workflow=False), "services", "prism3d", "volumes", 0)
                self.assertEqual(check(missing), [Problem(Rule.SOCKET_MOUNTS, "prism3d")])

    def test_an_external_database_replaces_postgres_for_every_app(self) -> None:
        valid = default(external=True)

        def check(config: object) -> list[Problem]:
            return check_external_database(
                config, DATABASE, FILAMENT_DATABASE, SESSION, projects_url=PROJECTS_DATABASE, workflow=True
            )

        self.assertEqual(check(valid), [])
        local = "postgres://prism3d@postgres/prism3d"
        cases: list[tuple[Problem, object]] = [
            (Problem(Rule.POSTGRES_VOLUME_REMOVED, "filament_data"), changed(valid, "volumes", "filament_data", to={})),
            (
                Problem(Rule.APP_DATABASE_URL, "projects"),
                changed(valid, "services", "projects", "environment", "DATABASE_URL", to=local),
            ),
            (
                Problem(Rule.SCHEMA_WAITS),
                changed(
                    valid,
                    "services",
                    "workshop-schema",
                    "depends_on",
                    to={"postgres": {"condition": "service_healthy"}},
                ),
            ),
            (
                Problem(Rule.SCHEMA_DATABASE),
                changed(valid, "services", "workshop-schema", "environment", "DATABASE_URL", to=local),
            ),
            (
                Problem(Rule.APP_WAITS_FOR_SCHEMA, "prism3d"),
                without(valid, "services", "prism3d", "depends_on", "workshop-schema"),
            ),
            (
                Problem(Rule.COMPOSE_APP_ENV),
                changed(valid, "services", "prism3d", "environment", "PRISM3D_FILAMENT_DATABASE_URL", to=DATABASE),
            ),
            (
                Problem(Rule.COMPOSE_APP_ENV),
                changed(
                    valid, "services", "prism3d", "environment", "PRISM3D_PRODUCTION_DATABASE_URL", to=PROJECTS_DATABASE
                ),
            ),
            (
                Problem(Rule.COMPOSE_APP_ENV),
                without(valid, "services", "prism3d", "environment", "PRISM3D_SESSION_KEY"),
            ),
        ]
        for problem, config in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check(config), [problem])

    def test_an_external_database_without_projects_keeps_the_schema_service(self) -> None:
        valid = default(external=True, projects=False, workflow=False)
        self.assertEqual(
            check_external_database(valid, DATABASE, FILAMENT_DATABASE, SESSION, projects_url=None, workflow=False),
            [],
        )
        kept = changed(valid, "services", "filament-postgres", to={})
        self.assertEqual(
            check_external_database(kept, DATABASE, FILAMENT_DATABASE, SESSION, projects_url=None, workflow=False),
            [Problem(Rule.POSTGRES_REMOVED, "filament-postgres"), Problem(Rule.SERVICES)],
        )

    def test_external_projects_is_independent_of_workflow_configuration(self) -> None:
        valid = default(external=True, workflow=False)

        def check(config: object) -> list[Problem]:
            return check_external_database(
                config, DATABASE, FILAMENT_DATABASE, SESSION, projects_url=PROJECTS_DATABASE, workflow=False
            )

        self.assertEqual(check(valid), [])
        overridden = changed(
            valid, "services", "workshop-schema", "environment", "PRISM3D_PRODUCTION_DATABASE_URL", to=DATABASE
        )
        self.assertEqual(check(overridden), [Problem(Rule.SCHEMA_DATABASE)])

    def test_the_collector_image_comes_from_the_telemetry_overlay(self) -> None:
        self.assertEqual(telemetry_image({"services": {"telemetry": {"image": COLLECTOR}}}), COLLECTOR)
        with self.assertRaises(ToolError):
            telemetry_image({"services": {}})

    def test_telemetry_is_opt_in_and_probes_filament_on_prism3d(self) -> None:
        valid = changed(
            default(),
            "services",
            "telemetry",
            to={
                "environment": {"FILAMENT_HEALTH_URL": "http://prism3d:8080/api/filament/health"},
            },
        )
        self.assertEqual(check_default(valid, URL), [Problem(Rule.SERVICES), Problem(Rule.NO_TELEMETRY)])
        self.assertEqual(check_telemetry_overlay(valid), [])
        stale = changed(
            valid,
            "services",
            "telemetry",
            "environment",
            "FILAMENT_HEALTH_URL",
            to="http://filament:8080/api/filament/health",
        )
        self.assertEqual(check_telemetry_overlay(stale), [Problem(Rule.TELEMETRY_FILAMENT)])


def env(**values: object) -> list[dict[str, object]]:
    return [
        {"name": name, **(value if isinstance(value, dict) else {"value": value})} for name, value in values.items()
    ]


def secret(name: str, key: str) -> dict[str, object]:
    return {"valueFrom": {"secretKeyRef": {"name": name, "key": key}}}


def probe(url: str) -> dict[str, object]:
    return {"exec": {"command": ["curl", "-fsS", "--max-time", "3", url]}}


def workflow_env(workflow: bool) -> dict[str, object]:
    values: dict[str, object] = {"WORKFLOW_PROFILE": "with_workflow" if workflow else "without_workflow"}
    if workflow:
        values["PROJECTS_PROFILE"] = "with_projects"
        values["PRISM3D_PRODUCTION_DATABASE_URL"] = secret("auth", "PRISM3D_PRODUCTION_DATABASE_URL")
        values["PRISM3D_HOST_GRANT_HISTORY"] = secret("auth", "PRISM3D_HOST_GRANT_HISTORY")
    return values


def schema_init(*, workflow: bool = True) -> dict[str, object]:
    return {
        "name": "workshop-schema",
        "image": "printer:alpha",
        "command": ["prism3d", "migrate"],
        "securityContext": {"runAsUser": 10001, "allowPrivilegeEscalation": False},
        "env": env(
            DATABASE_URL=secret("auth", "DATABASE_URL"),
            PRISM3D_MACHINES_DATABASE_URL=secret("auth", "PRISM3D_MACHINES_DATABASE_URL"),
            PRISM3D_FILAMENT_DATABASE_URL=secret("auth", "PRISM3D_FILAMENT_DATABASE_URL"),
            **workflow_env(workflow),
        ),
    }


def ingress_init() -> dict[str, object]:
    return {
        "name": "ingress-directory",
        "image": "printer:alpha",
        "command": ["install", "-d", "-m", "0700", "/ingress/private"],
        "securityContext": {"runAsUser": 10001, "runAsGroup": 10001, "allowPrivilegeEscalation": False},
        "volumeMounts": [{"name": "workshop-ingress", "mountPath": "/ingress"}],
    }


def helm_ingress_mount(*, read_only: bool = False) -> dict[str, object]:
    mount: dict[str, object] = {"name": "workshop-ingress", "mountPath": "/run/prism3d/ingress", "subPath": "private"}
    if read_only:
        mount["readOnly"] = True
    return mount


def helm_volumes() -> list[dict[str, object]]:
    return [
        {"name": "ingress"},
        {"name": "workshop-ingress", "emptyDir": {"medium": "Memory", "sizeLimit": "1Mi"}},
        {"name": "settings", "secret": {"secretName": "settings", "items": [{"key": "key", "path": "key"}]}},
    ]


def server(*, workflow: bool = True) -> dict[str, object]:
    return {
        "name": "prism3d",
        "image": "printer:alpha",
        "command": ["prism3d"],
        "securityContext": {"runAsUser": 10001, "allowPrivilegeEscalation": False},
        "startupProbe": probe("http://127.0.0.1:8082/health"),
        "readinessProbe": {
            "exec": {
                "command": [
                    "curl",
                    "-fsS",
                    "--fail-early",
                    "--max-time",
                    "3",
                    "http://127.0.0.1:8082/health",
                    "http://127.0.0.1:8082/api/filament/health",
                ]
            },
            "timeoutSeconds": 7,
        },
        "env": env(
            DATABASE_URL=secret("auth", "DATABASE_URL"),
            PRISM3D_PUBLIC_URL=URL,
            PRISM3D_BIND="127.0.0.1:8082",
            PRISM3D_SESSION_KEY=secret("auth", "PRISM3D_SESSION_KEY"),
            PRISM3D_FILAMENT_DATABASE_URL=secret("auth", "PRISM3D_FILAMENT_DATABASE_URL"),
            PRISM3D_MACHINES_DATABASE_URL=secret("auth", "PRISM3D_MACHINES_DATABASE_URL"),
            PRISM3D_FILAMENT_PROXY_SOCKET="/run/prism3d/ingress/workshop.sock",
            PRISM3D_SETTINGS_KEY_FILE="/run/prism3d/settings/key",
            **workflow_env(workflow),
        ),
        "volumeMounts": [
            {"name": "providers", "readOnly": True},
            {"name": "staging", "readOnly": True},
            {"name": "settings", "mountPath": "/run/prism3d/settings", "readOnly": True},
            helm_ingress_mount(),
        ],
    }


def proxy_container(**values: object) -> dict[str, object]:
    return {
        "name": "proxy",
        "readinessProbe": {"httpGet": {"path": "/health", "port": "proxy"}},
        "securityContext": {"runAsUser": 10001, "runAsGroup": 10001, "allowPrivilegeEscalation": False},
        "volumeMounts": [
            {"name": "ingress", "mountPath": "/etc/caddy", "readOnly": True},
            helm_ingress_mount(read_only=True),
        ],
        "env": env(XDG_DATA_HOME="/tmp", XDG_CONFIG_HOME="/tmp", **values),
    }


def full_chart() -> list[object]:
    database = secret("auth", "PRISM3D_PROJECTS_DATABASE_URL")
    projects = {
        "name": "projects",
        "image": "projects:alpha",
        "readinessProbe": probe("http://127.0.0.1:8084/health"),
        "env": env(
            DATABASE_URL=database,
            PRISM3D_PUBLIC_URL=URL,
            PROJECT_BIND="127.0.0.1:8084",
            PROJECT_STORAGE_DATA_DIR="/var/lib/project-storage",
        ),
    }
    telemetry = {
        "name": "telemetry",
        "image": COLLECTOR,
        "env": env(PRISM3D_OTLP_HOST=OTLP, FILAMENT_HEALTH_URL="http://127.0.0.1:8082/api/filament/health"),
    }
    pod = {
        "automountServiceAccountToken": False,
        "initContainers": [{"name": "staging-directory"}, ingress_init(), schema_init()],
        "containers": [server(), projects, proxy_container(), telemetry],
        "volumes": helm_volumes(),
    }
    return [
        {"kind": "ConfigMap", "data": {"Caddyfile": "policy", "health.yaml": "health"}},
        {"kind": "StatefulSet", "spec": {"replicas": 1, "template": {"spec": pod}}},
        {
            "kind": "Service",
            "spec": {"type": "ClusterIP", "ports": [{"targetPort": "proxy"}], "publishNotReadyAddresses": True},
        },
    ]


POD = (1, "spec", "template", "spec")
INGRESS_INIT = (*POD, "initContainers", 1)
SCHEMA_INIT = (*POD, "initContainers", 2)
PRISM3D = (*POD, "containers", 0)
PROJECTS = (*POD, "containers", 1)
PROXY = (*POD, "containers", 2)
TELEMETRY = (*POD, "containers", 3)


class WorkshopChart(unittest.TestCase):
    def check(self, rendered: object) -> list[Problem]:
        assert isinstance(rendered, list)
        return check_full_chart(rendered, "policy", "health", COLLECTOR, URL, OTLP)

    def test_the_chart_with_every_option_on_has_no_problem(self) -> None:
        self.assertEqual(self.check(full_chart()), [])

    def test_each_departure_from_the_full_chart_is_named(self) -> None:
        valid = full_chart()
        cases: list[tuple[Problem, object]] = [
            (Problem(Rule.INGRESS_POLICY), changed(valid, 0, "data", "Caddyfile", to="edited")),
            (Problem(Rule.HEALTH_POLICY), changed(valid, 0, "data", "health.yaml", to="edited")),
            (Problem(Rule.ONE_REPLICA), changed(valid, 1, "spec", "replicas", to=2)),
            (Problem(Rule.SERVICE_ACCOUNT_TOKEN), without(valid, *POD, "automountServiceAccountToken")),
            (Problem(Rule.SERVICE), changed(valid, 2, "spec", "type", to="LoadBalancer")),
            (
                Problem(Rule.SERVICE),
                changed(valid, 2, "spec", "ports", to=[{"targetPort": "proxy"}, {"targetPort": 8082}]),
            ),
            (Problem(Rule.SERVICE), changed(valid, 2, "spec", "publishNotReadyAddresses", to=False)),
            (Problem(Rule.PROXY_PROBE), changed(valid, *PROXY, "readinessProbe", "httpGet", "path", to="/")),
            (Problem(Rule.PRINTER_CONTAINER), changed(valid, *PRISM3D, "restartPolicy", to="Never")),
            (Problem(Rule.PRINTER_CONTAINER), without(valid, *PRISM3D, "startupProbe")),
            (Problem(Rule.IMAGE, "projects"), changed(valid, *PROJECTS, "image", to="projects:latest")),
            (Problem(Rule.IMAGE, "telemetry"), changed(valid, *TELEMETRY, "image", to="otel/collector:2")),
            (Problem(Rule.APP_PROBE, "prism3d"), without(valid, *PRISM3D, "readinessProbe")),
            (
                Problem(Rule.APP_PUBLIC_URL, "prism3d"),
                changed(valid, *PRISM3D, "env", 1, "value", to="http://localhost"),
            ),
            (Problem(Rule.PRINTER_ENVIRONMENT), changed(valid, *PRISM3D, "env", 2, "value", to="0.0.0.0:8082")),
            (
                Problem(Rule.PRIVATE_ENVIRONMENT, "projects"),
                added(valid, *PROJECTS, "env", item={"name": "PRISM3D_SESSION_KEY", "value": "key"}),
            ),
            (Problem(Rule.PROJECTS_ENVIRONMENT), changed(valid, *PROJECTS, "env", 2, "value", to="0.0.0.0:8084")),
            (Problem(Rule.PRINTER_MOUNTS), changed(valid, *PRISM3D, "volumeMounts", 1, "readOnly", to=False)),
            (Problem(Rule.PROXY_MOUNTS), added(valid, *PROXY, "volumeMounts", item={"name": "settings"})),
            (Problem(Rule.TELEMETRY_DESTINATION), changed(valid, *TELEMETRY, "env", 0, "value", to="elsewhere:4318")),
        ]
        for problem, rendered in cases:
            with self.subTest(problem=problem):
                self.assertEqual(self.check(rendered), [problem])

    def test_helm_uses_a_migration_only_init_and_not_a_restartable_server_sidecar(self) -> None:
        valid = full_chart()
        cases = (
            (Rule.SCHEMA_INIT, changed(valid, *SCHEMA_INIT, "restartPolicy", to="Always")),
            (Rule.SCHEMA_INIT, changed(valid, *SCHEMA_INIT, "command", to=["prism3d"])),
            (Rule.SCHEMA_INIT, changed(valid, *SCHEMA_INIT, "image", to="earlier:alpha")),
            (Rule.SCHEMA_INIT, without(valid, *SCHEMA_INIT, "env", 1)),
            (
                Rule.SCHEMA_INIT,
                added(
                    valid,
                    *SCHEMA_INIT,
                    "env",
                    item={"name": "PRISM3D_SESSION_KEY", **secret("auth", "PRISM3D_SESSION_KEY")},
                ),
            ),
            (Rule.PRINTER_CONTAINER, added(valid, *POD, "initContainers", item={"name": "prism3d"})),
        )
        for rule, rendered in cases:
            with self.subTest(rule=rule):
                self.assertEqual(self.check(rendered), [Problem(rule)])

    def test_helm_requires_a_probe_of_the_filament_tcp_route(self) -> None:
        valid = full_chart()
        cases = (
            (Problem(Rule.APP_PROBE, "prism3d"), without(valid, *PRISM3D, "readinessProbe", "exec", "command", -1)),
            (Problem(Rule.APP_PROBE, "prism3d"), changed(valid, *PRISM3D, "readinessProbe", "timeoutSeconds", to=4)),
            (
                Problem(Rule.PRINTER_ENVIRONMENT),
                changed(valid, *PRISM3D, "env", 3, "valueFrom", "secretKeyRef", "key", to="DATABASE_URL"),
            ),
            (Problem(Rule.SETTINGS_KEY), changed(valid, *POD, "volumes", 2, "secret", "secretName", to="auth")),
            (Problem(Rule.CONTAINERS), added(valid, *POD, "containers", item={"name": "filament"})),
            (
                Problem(Rule.TELEMETRY_FILAMENT),
                changed(valid, *TELEMETRY, "env", 1, "value", to="http://127.0.0.1:8083/api/filament/health"),
            ),
        )
        for problem, rendered in cases:
            with self.subTest(problem=problem):
                self.assertEqual(self.check(rendered), [problem])

    def test_postgres_owners_get_only_their_own_secret_and_projects_keeps_its_data_path(self) -> None:
        postgres = frozenset({"host", "machines", "filament", "projects", "production"})
        valid = full_chart()
        self.assertEqual(check_chart_databases(valid, postgres), [])
        cases = (
            (
                Problem(Rule.CHART_DATABASE, "projects"),
                changed(valid, *PROJECTS, "env", 0, to={"name": "DATABASE_URL", "value": DATABASE}),
            ),
            (
                Problem(Rule.CHART_DATABASE, "projects"),
                added(
                    valid,
                    *PROJECTS,
                    "env",
                    item={"name": "PRISM3D_STORAGE_DATABASE_URL", **secret("auth", "PRISM3D_STORAGE_DATABASE_URL")},
                ),
            ),
            (
                Problem(Rule.CHART_DATABASE, "prism3d"),
                changed(valid, *PRISM3D, "env", 4, "valueFrom", "secretKeyRef", "key", to="DATABASE_URL"),
            ),
            (Problem(Rule.CHART_DATABASE, "projects"), without(valid, *PROJECTS, "env", 3)),
        )
        for problem, rendered in cases:
            with self.subTest(problem=problem):
                assert isinstance(rendered, list)
                self.assertEqual(check_chart_databases(rendered, postgres), [problem])

    def test_helm_keeps_the_socket_private_to_prism3d_and_the_read_only_proxy(self) -> None:
        valid = full_chart()
        cases = (
            (Problem(Rule.SOCKET_VOLUME), without(valid, *POD, "volumes", 1, "emptyDir", "medium")),
            (Problem(Rule.SOCKET_INIT), changed(valid, *INGRESS_INIT, "command", 3, to="0770")),
            (Problem(Rule.SOCKET_INIT), changed(valid, *INGRESS_INIT, "securityContext", "runAsUser", to=0)),
            (Problem(Rule.PROXY_RUNTIME), changed(valid, *PROXY, "securityContext", "runAsGroup", to=0)),
            (Problem(Rule.PROXY_MOUNTS), without(valid, *PROXY, "volumeMounts", 1, "readOnly")),
            (Problem(Rule.SOCKET_MOUNTS, "prism3d"), without(valid, *PRISM3D, "volumeMounts", 3, "subPath")),
            (
                Problem(Rule.SOCKET_MOUNTS, "telemetry"),
                changed(valid, *TELEMETRY, "volumeMounts", to=[helm_ingress_mount()]),
            ),
            (
                Problem(Rule.SOCKET_MOUNTS, "staging-directory"),
                changed(valid, *POD, "initContainers", 0, "volumeMounts", to=[helm_ingress_mount()]),
            ),
            (
                Problem(Rule.PRIVATE_ENVIRONMENT, "proxy"),
                added(
                    valid,
                    *PROXY,
                    "env",
                    item={"name": "PRISM3D_FILAMENT_DATABASE_URL", **secret("auth", "PRISM3D_FILAMENT_DATABASE_URL")},
                ),
            ),
        )
        for problem, rendered in cases:
            with self.subTest(problem=problem):
                self.assertEqual(self.check(rendered), [problem])


def pod(containers: list[str], *, project_env: list[dict[str, object]] | None = None) -> list[object]:
    def container(name: str) -> dict[str, object]:
        if name == "prism3d":
            return server(workflow=False)
        if name == "proxy":
            return proxy_container(PROJECTS_PROFILE="without_projects", WORKFLOW_PROFILE="without_workflow")
        return {"name": name, "env": project_env or []}

    spec = {
        "initContainers": [ingress_init(), schema_init(workflow=False)],
        "containers": [container(name) for name in containers],
        "volumes": helm_volumes(),
    }
    return [{"kind": "StatefulSet", "spec": {"template": {"spec": spec}}}]


class SmallerWorkshopCharts(unittest.TestCase):
    def test_without_projects_only_prism3d_and_the_proxy_run_and_the_proxy_is_told(self) -> None:
        valid = pod(["prism3d", "proxy"])
        self.assertEqual(check_minimal_chart(valid), [])
        with_projects = pod(["prism3d", "projects", "proxy"])
        self.assertEqual(check_minimal_chart(with_projects), [Problem(Rule.CONTAINERS)])
        staging = added(valid, 0, "spec", "template", "spec", "volumes", item={"name": "staging"})
        untold = without(valid, 0, "spec", "template", "spec", "containers", 1, "env", -1)
        no_socket = without(valid, 0, "spec", "template", "spec", "containers", 0, "volumeMounts", -1)
        for rendered, problem in (
            (staging, Problem(Rule.VOLUMES)),
            (untold, Problem(Rule.PROXY_PROFILES)),
            (no_socket, Problem(Rule.SOCKET_MOUNTS, "prism3d")),
        ):
            assert isinstance(rendered, list)
            self.assertEqual(check_minimal_chart(rendered), [problem])

    def test_without_the_workflow_projects_stays_but_staging_goes(self) -> None:
        names = ["prism3d", "projects", "proxy"]
        valid = pod(names)
        self.assertEqual(check_chart_without_workflow(valid), [])
        self.assertEqual(check_chart_without_workflow(pod(["prism3d", "proxy"])), [Problem(Rule.CONTAINERS)])
        staging = added(valid, 0, "spec", "template", "spec", "volumes", item={"name": "staging"})
        assert isinstance(staging, list)
        self.assertEqual(check_chart_without_workflow(staging), [Problem(Rule.STAGING_MOUNT)])
        staged = pod(names, project_env=env(PROJECT_STAGING_DIR="/staging"))
        self.assertEqual(check_chart_without_workflow(staged), [Problem(Rule.STAGING_DIRECTORY)])

    def test_the_database_chart_is_one_headless_replica_with_a_claim_and_no_secret(self) -> None:
        claim = {"metadata": {"name": "data"}}
        valid: list[object] = [
            {"kind": "Service", "spec": {"clusterIP": "None"}},
            {"kind": "StatefulSet", "spec": {"replicas": 1, "volumeClaimTemplates": [claim]}},
        ]
        self.assertEqual(check_database_chart(valid), [])
        cases: list[tuple[Rule, object]] = [
            (Rule.DATABASE_SERVICE, changed(valid, 0, "spec", "clusterIP", to="10.0.0.1")),
            (Rule.ONE_REPLICA, changed(valid, 1, "spec", "replicas", to=3)),
            (Rule.DATABASE_CLAIM, changed(valid, 1, "spec", "volumeClaimTemplates", to=[])),
            (Rule.DATABASE_SECRET, [*valid, {"kind": "Secret"}]),
        ]
        for rule, rendered in cases:
            with self.subTest(rule=rule):
                assert isinstance(rendered, list)
                self.assertEqual(check_database_chart(rendered), [Problem(rule)])


class CaddyFilamentPolicy(unittest.TestCase):
    def test_filament_routing_rejects_a_tcp_fallback_or_missing_path(self) -> None:
        valid = adapted_caddy()
        self.assertEqual(check_caddy_filament(valid), [])
        cases = (
            added(valid, *CADDY_ROUTE, *CADDY_PROXY, "upstreams", item={"dial": "ignored.invalid:8083"}),
            changed(valid, *CADDY_ROUTE, *CADDY_PROXY, "upstreams", 0, "dial", to="ignored.invalid:8083"),
            without(valid, *CADDY_ROUTE, "match", 0, "path", -1),
        )
        for adapted in cases:
            with self.subTest(adapted=adapted):
                self.assertEqual(check_caddy_filament(adapted), [Problem(Rule.CADDY_FILAMENT_UPSTREAM)])

    def test_address_headers_must_replace_untrusted_values_not_append_them(self) -> None:
        valid = adapted_caddy()
        headers = (*CADDY_ROUTE, *CADDY_PROXY, "headers", "request")
        for replacement in (
            {"add": {"X-Prism3d-Client-Address": ["{http.request.remote.host}"]}},
            {"set": {"X-Prism3d-Client-Address": ["{http.request.remote.host}"]}},
        ):
            with self.subTest(replacement=replacement):
                self.assertEqual(
                    check_caddy_filament(changed(valid, *headers, to=replacement)),
                    [Problem(Rule.CADDY_ADDRESS_HEADERS)],
                )


CADDY_ROUTE = ("apps", "http", "servers", "srv0", "routes", 0)
CADDY_PROXY = ("handle", 0, "routes", 0, "handle", 0)


def adapted_caddy() -> dict[str, object]:
    handler = {
        "handler": "reverse_proxy",
        "upstreams": [{"dial": "unix//run/prism3d/ingress/workshop.sock"}],
        "headers": {
            "request": {
                "set": {
                    "X-Prism3d-Client-Address": ["{http.request.remote.host}"],
                    "X-Prism3d-Forwarded-For": ["{http.request.header.X-Forwarded-For}"],
                }
            }
        },
    }
    route = {
        "match": [{"path": ["/filament", "/filament/*", "/api/filament/*", "/spoolman/*"]}],
        "handle": [{"handler": "subroute", "routes": [{"handle": [handler]}]}],
    }
    return {"apps": {"http": {"servers": {"srv0": {"routes": [route]}}}}}


if __name__ == "__main__":
    unittest.main()
