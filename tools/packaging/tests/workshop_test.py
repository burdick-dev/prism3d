import unittest

from tools.packaging.checks import Problem
from tools.packaging.tests.mutate import added, changed, without
from tools.packaging.workshop import (
    Rule,
    check_chart_without_workflow,
    check_database_chart,
    check_default,
    check_external_database,
    check_external_database_without_projects,
    check_full_chart,
    check_minimal_chart,
    check_no_projects,
    check_no_workflow,
    telemetry_image,
)
from tools.process import ToolError

URL = "https://workshop.example.org"
DATABASE = "postgres://db.example.org/prism3d"
LOCAL_DATABASE = "postgres://prism3d@postgres/prism3d"
OTLP = "collector.example.org:4318"
COLLECTOR = "otel/collector:1"


def default(database: str = LOCAL_DATABASE) -> dict[str, object]:
    def app(**extra: object) -> dict[str, object]:
        return {
            "environment": {"PRISM3D_PUBLIC_URL": URL, "DATABASE_URL": database},
            "networks": {"database": None, "default": None},
            **extra,
        }

    def completed() -> dict[str, object]:
        return {"workshop-schema": {"condition": "service_completed_successfully", "required": True}}

    healthy = "http://127.0.0.1:8080/health"
    filament = app(
        depends_on=completed(),
        environment={"PRISM3D_PUBLIC_URL": URL, "DATABASE_URL": database, "FILAMENT_MODE": "bundled"},
        healthcheck={"test": ["CMD", "curl", "-fsS", "http://127.0.0.1:8080/api/filament/health"]},
    )
    prism3d = app(
        scale=1,
        container_name="workshop-check-prism3d-1",
        build={"target": "prism3d"},
        depends_on=completed(),
        healthcheck={"test": ["CMD", "curl", "-fsS", healthy]},
    )
    proxy = {
        "ports": [{"host_ip": "127.0.0.1", "target": 8080}],
        "networks": {"default": None},
        "depends_on": {"prism3d": {"condition": "service_healthy"}},
        "healthcheck": {"test": ["CMD", "wget", "-q", "-O", "/dev/null", healthy]},
    }
    schema = {
        "build": {"target": "prism3d"},
        "entrypoint": ["prism3d", "migrate"],
        "environment": {"DATABASE_URL": database},
        "networks": {"database": None},
        "depends_on": {"postgres": {"condition": "service_healthy"}},
        "restart": "no",
    }
    postgres = {
        "volumes": [{"source": "postgres_data"}],
        "networks": {"database": None},
        "healthcheck": {"test": ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", "prism3d", "-d", "prism3d"]},
    }
    return {
        "networks": {"database": {"internal": True}},
        "volumes": {"postgres_data": {}},
        "services": {
            "proxy": proxy,
            "prism3d": prism3d,
            "postgres": postgres,
            "workshop-schema": schema,
            "filament": filament,
            "projects": app(),
        },
    }


class DefaultWorkshop(unittest.TestCase):
    def test_the_package_as_shipped_has_no_problem(self) -> None:
        self.assertEqual(check_default(default(), URL), [])

    def test_each_departure_from_the_default_package_is_named(self) -> None:
        valid = default()
        open_port = {"host_ip": "0.0.0.0", "target": 5432}
        cases: list[tuple[Problem, object]] = [
            (Problem(Rule.DATABASE_NETWORK_INTERNAL), changed(valid, "networks", "database", "internal", to=False)),
            (Problem(Rule.ONE_LOOPBACK_PORT), changed(valid, "services", "postgres", "ports", to=[open_port])),
            (Problem(Rule.PROXY_PORT), changed(valid, "services", "proxy", "ports", 0, "target", to=80)),
            (Problem(Rule.ONE_PRINTER_SERVICE), changed(valid, "services", "prism3d", "scale", to=2)),
            (Problem(Rule.ONE_PRINTER_SERVICE), without(valid, "services", "prism3d", "container_name")),
            (
                Problem(Rule.POSTGRES_VOLUME),
                changed(valid, "services", "postgres", "volumes", 0, "source", to="scratch"),
            ),
            (Problem(Rule.POSTGRES_NETWORK), changed(valid, "services", "postgres", "networks", "default", to=None)),
            (Problem(Rule.PROXY_NETWORK), changed(valid, "services", "proxy", "networks", "database", to=None)),
            (
                Problem(Rule.FILAMENT_BUNDLED),
                changed(valid, "services", "filament", "environment", "FILAMENT_MODE", to="standalone"),
            ),
            (
                Problem(Rule.APP_PUBLIC_URL, "projects"),
                changed(valid, "services", "projects", "environment", "PRISM3D_PUBLIC_URL", to="http://localhost"),
            ),
            (
                Problem(Rule.APP_DATABASE_NETWORK, "prism3d"),
                without(valid, "services", "prism3d", "networks", "database"),
            ),
            (Problem(Rule.NO_TELEMETRY), changed(valid, "services", "telemetry", to={"image": COLLECTOR})),
        ]
        for problem, config in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check_default(config, URL), [problem])

    def test_workshop_server_and_filament_wait_for_completed_schema_not_app_health(self) -> None:
        valid = default()
        for app in ("prism3d", "filament"):
            path = ("services", app, "depends_on", "workshop-schema")
            cases = (
                without(valid, *path),
                changed(valid, *path, "condition", to="service_started"),
                changed(valid, *path, "required", to=False),
                changed(valid, *path[:3], "proxy", to={"condition": "service_healthy"}),
            )
            for config in cases:
                with self.subTest(app=app, config=config):
                    self.assertEqual(check_default(config, URL), [Problem(Rule.APP_WAITS_FOR_SCHEMA, app)])

    def test_schema_is_one_shot_after_postgres_and_proxy_waits_for_the_server(self) -> None:
        valid = default()
        schema = ("services", "workshop-schema")
        cases = (
            (Rule.SCHEMA_SERVICE, changed(valid, *schema, "entrypoint", to=["prism3d"])),
            (Rule.SCHEMA_SERVICE, changed(valid, *schema, "restart", to="on-failure")),
            (Rule.SCHEMA_DATABASE, changed(valid, *schema, "environment", "PRISM3D_SESSION_KEY", to="test")),
            (Rule.SCHEMA_WAITS, without(valid, *schema, "depends_on")),
            (
                Rule.PROXY_WAITS,
                changed(valid, "services", "proxy", "depends_on", "prism3d", "condition", to="service_started"),
            ),
        )
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(check_default(config, URL), [Problem(rule)])
        self.assertEqual(
            check_default(without(valid, "services", "proxy", "healthcheck"), URL),
            [Problem(Rule.COMPOSE_PROBE, "proxy")],
        )


def no_workflow() -> dict[str, object]:
    return {
        "volumes": {"postgres_data": {}},
        "services": {
            "projects": {"environment": {}},
            "proxy": {"environment": {"WORKFLOW_PROFILE": "without_workflow"}},
        },
    }


def no_projects() -> dict[str, object]:
    profiles = {"PROJECTS_PROFILE": "without_projects", "WORKFLOW_PROFILE": "without_workflow"}
    return {
        "volumes": {"postgres_data": {}, "prism3d_settings": {}},
        "services": {
            "filament": {},
            "postgres": {},
            "prism3d": {},
            "proxy": {"environment": profiles},
            "workshop-schema": {},
        },
    }


def external_database() -> object:
    valid = without(without(default(DATABASE), "services", "postgres"), "volumes", "postgres_data")
    no_gate = without(valid, "services", "workshop-schema", "depends_on")
    return changed(no_gate, "services", "workshop-schema", "networks", to={"default": None})


class WorkshopOverlays(unittest.TestCase):
    def test_turning_the_workflow_off_removes_staging_and_tells_the_proxy(self) -> None:
        valid = no_workflow()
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
            check_no_workflow(without(no_workflow(), "services", "projects")), [Problem(Rule.PROJECTS_KEPT)]
        )

    def test_turning_projects_off_leaves_only_the_core_services_and_volumes(self) -> None:
        valid = no_projects()
        self.assertEqual(check_no_projects(valid), [])
        cases: list[tuple[Rule, object]] = [
            (Rule.SERVICES, changed(valid, "services", "rustfs", to={})),
            (Rule.VOLUMES, changed(valid, "volumes", "projects_blobs", to={})),
            (Rule.PROXY_PROFILES, changed(valid, "services", "proxy", "environment", "EXTRA", to="1")),
        ]
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(check_no_projects(config), [Problem(rule)])

    def test_an_external_database_replaces_postgres_for_every_app(self) -> None:
        valid = external_database()
        self.assertEqual(check_external_database(valid, DATABASE), [])
        local = "postgres://prism3d@postgres/prism3d"
        cases: list[tuple[Problem, object]] = [
            (Problem(Rule.POSTGRES_REMOVED), changed(valid, "services", "postgres", to={})),
            (Problem(Rule.POSTGRES_VOLUME_REMOVED), changed(valid, "volumes", "postgres_data", to={})),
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
                Problem(Rule.APP_WAITS_FOR_SCHEMA, "filament"),
                without(valid, "services", "filament", "depends_on", "workshop-schema"),
            ),
        ]
        for problem, config in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check_external_database(config, DATABASE), [problem])

    def test_an_external_database_without_projects_keeps_the_schema_service(self) -> None:
        valid: dict[str, object] = {"services": {"filament": {}, "prism3d": {}, "proxy": {}, "workshop-schema": {}}}
        self.assertEqual(check_external_database_without_projects(valid), [])
        kept = changed(valid, "services", "postgres", to={})
        self.assertEqual(check_external_database_without_projects(kept), [Problem(Rule.SERVICES)])

    def test_the_collector_image_comes_from_the_telemetry_overlay(self) -> None:
        self.assertEqual(telemetry_image({"services": {"telemetry": {"image": COLLECTOR}}}), COLLECTOR)
        with self.assertRaises(ToolError):
            telemetry_image({"services": {}})


def env(**values: object) -> list[dict[str, object]]:
    return [
        {"name": name, **(value if isinstance(value, dict) else {"value": value})} for name, value in values.items()
    ]


def secret(name: str, key: str) -> dict[str, object]:
    return {"valueFrom": {"secretKeyRef": {"name": name, "key": key}}}


def probe(url: str) -> dict[str, object]:
    return {"exec": {"command": ["curl", "-fsS", "--max-time", "3", url]}}


def schema_init() -> dict[str, object]:
    return {
        "name": "workshop-schema",
        "image": "printer:alpha",
        "command": ["prism3d", "migrate"],
        "securityContext": {"runAsUser": 10001, "allowPrivilegeEscalation": False},
        "env": env(DATABASE_URL=secret("auth", "DATABASE_URL")),
    }


def server() -> dict[str, object]:
    return {
        "name": "prism3d",
        "image": "printer:alpha",
        "command": ["prism3d"],
        "securityContext": {"runAsUser": 10001, "allowPrivilegeEscalation": False},
        "startupProbe": probe("http://127.0.0.1:8082/health"),
        "readinessProbe": probe("http://127.0.0.1:8082/health"),
        "env": env(
            DATABASE_URL=secret("auth", "DATABASE_URL"),
            PRISM3D_PUBLIC_URL=URL,
            PRISM3D_BIND="127.0.0.1:8082",
            PRISM3D_SESSION_KEY=secret("auth", "PRISM3D_SESSION_KEY"),
        ),
        "volumeMounts": [{"name": "providers", "readOnly": True}, {"name": "staging", "readOnly": True}],
    }


def full_chart() -> list[object]:
    database = secret("auth", "DATABASE_URL")
    filament = {
        "name": "filament",
        "image": "filament:alpha",
        "readinessProbe": probe("http://127.0.0.1:8083/api/filament/health"),
        "env": env(
            DATABASE_URL=database, PRISM3D_PUBLIC_URL=URL, FILAMENT_BIND="127.0.0.1:8083", FILAMENT_MODE="bundled"
        ),
    }
    projects = {
        "name": "projects",
        "image": "projects:alpha",
        "readinessProbe": probe("http://127.0.0.1:8084/health"),
        "env": env(
            DATABASE_URL=database,
            PRISM3D_PUBLIC_URL=URL,
            PROJECT_BIND="127.0.0.1:8084",
            PROJECT_S3_SECRET_ACCESS_KEY=secret("s3", "secret"),
        ),
    }
    proxy = {
        "name": "proxy",
        "readinessProbe": {"httpGet": {"path": "/health", "port": "proxy"}},
        "volumeMounts": [{"name": "ingress"}],
    }
    telemetry = {"name": "telemetry", "image": COLLECTOR, "env": env(PRISM3D_OTLP_HOST=OTLP)}
    pod = {
        "automountServiceAccountToken": False,
        "initContainers": [{"name": "staging-directory"}, schema_init()],
        "containers": [server(), filament, projects, proxy, telemetry],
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
SCHEMA_INIT = (*POD, "initContainers", 1)
PRISM3D = (*POD, "containers", 0)
FILAMENT = (*POD, "containers", 1)
PROJECTS = (*POD, "containers", 2)
PROXY = (*POD, "containers", 3)
TELEMETRY = (*POD, "containers", 4)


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
            (Problem(Rule.APP_PROBE, "filament"), without(valid, *FILAMENT, "readinessProbe")),
            (
                Problem(Rule.APP_DATABASE_SECRET, "projects"),
                changed(valid, *PROJECTS, "env", 0, to={"name": "DATABASE_URL", "value": DATABASE}),
            ),
            (
                Problem(Rule.APP_PUBLIC_URL, "prism3d"),
                changed(valid, *PRISM3D, "env", 1, "value", to="http://localhost"),
            ),
            (Problem(Rule.PRINTER_ENVIRONMENT), changed(valid, *PRISM3D, "env", 2, "value", to="0.0.0.0:8082")),
            (Problem(Rule.FILAMENT_ENVIRONMENT), changed(valid, *FILAMENT, "env", 3, "value", to="standalone")),
            (
                Problem(Rule.FILAMENT_ENVIRONMENT),
                added(valid, *FILAMENT, "env", item={"name": "PRISM3D_SESSION_KEY", "value": "key"}),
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
            (
                Rule.SCHEMA_INIT,
                added(
                    valid,
                    *SCHEMA_INIT,
                    "env",
                    item={"name": "PRISM3D_SESSION_KEY", **secret("auth", "PRISM3D_SESSION_KEY")},
                ),
            ),
            (Rule.PRINTER_CONTAINER, added(valid, *POD, "initContainers", item=server())),
        )
        for rule, rendered in cases:
            with self.subTest(rule=rule):
                self.assertEqual(self.check(rendered), [Problem(rule)])


def pod(containers: list[str], volumes: list[str], env_of: dict[str, list[dict[str, object]]]) -> list[object]:
    def container(name: str) -> dict[str, object]:
        if name == "prism3d":
            return server()
        return {"name": name, "env": env_of.get(name, [])}

    spec = {
        "initContainers": [schema_init()],
        "containers": [container(name) for name in containers],
        "volumes": [{"name": name} for name in volumes],
    }
    return [{"kind": "StatefulSet", "spec": {"template": {"spec": spec}}}]


class SmallerWorkshopCharts(unittest.TestCase):
    def test_without_projects_the_pod_runs_three_containers_and_the_proxy_is_told(self) -> None:
        profiles = env(PROJECTS_PROFILE="without_projects", WORKFLOW_PROFILE="without_workflow")
        valid = pod(["prism3d", "filament", "proxy"], ["ingress", "settings"], {"proxy": profiles})
        self.assertEqual(check_minimal_chart(valid), [])
        with_projects = pod(["prism3d", "filament", "projects", "proxy"], ["ingress", "settings"], {"proxy": profiles})
        self.assertEqual(check_minimal_chart(with_projects), [Problem(Rule.CONTAINERS)])
        staging = pod(["prism3d", "filament", "proxy"], ["ingress", "settings", "staging"], {"proxy": profiles})
        self.assertEqual(check_minimal_chart(staging), [Problem(Rule.VOLUMES)])
        untold = pod(["prism3d", "filament", "proxy"], ["ingress", "settings"], {"proxy": profiles[:1]})
        self.assertEqual(check_minimal_chart(untold), [Problem(Rule.PROXY_PROFILES)])

    def test_without_the_workflow_projects_stays_but_staging_goes(self) -> None:
        names = ["prism3d", "filament", "projects", "proxy"]
        self.assertEqual(check_chart_without_workflow(pod(names, ["ingress"], {})), [])
        self.assertEqual(
            check_chart_without_workflow(pod(names[:2] + names[3:], ["ingress"], {})), [Problem(Rule.CONTAINERS)]
        )
        self.assertEqual(
            check_chart_without_workflow(pod(names, ["ingress", "staging"], {})), [Problem(Rule.STAGING_MOUNT)]
        )
        staged = pod(names, ["ingress"], {"projects": env(PROJECT_STAGING_DIR="/staging")})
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


if __name__ == "__main__":
    unittest.main()
