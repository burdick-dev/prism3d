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
OTLP = "collector.example.org:4318"
COLLECTOR = "otel/collector:1"


def app(**extra: object) -> dict[str, object]:
    return {"environment": {"PRISM3D_PUBLIC_URL": URL}, "networks": {"database": None, "default": None}, **extra}


def default() -> dict[str, object]:
    filament = app(depends_on={"prism3d": {"condition": "service_healthy"}})
    filament["environment"] = {"PRISM3D_PUBLIC_URL": URL, "FILAMENT_MODE": "bundled"}
    return {
        "networks": {"database": {"internal": True}},
        "services": {
            "proxy": {"ports": [{"host_ip": "127.0.0.1", "target": 8080}], "networks": {"default": None}},
            "prism3d": app(scale=1, container_name="workshop-check-prism3d-1"),
            "postgres": {"volumes": [{"source": "postgres_data"}], "networks": {"database": None}},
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
                Problem(Rule.FILAMENT_WAITS),
                changed(valid, "services", "filament", "depends_on", "prism3d", "condition", to="service_started"),
            ),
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
        "services": {"filament": {}, "postgres": {}, "prism3d": {}, "proxy": {"environment": profiles}},
    }


def external_database() -> dict[str, object]:
    def service(**extra: object) -> dict[str, object]:
        return {"environment": {"DATABASE_URL": DATABASE}, "depends_on": {}, **extra}

    filament = service(depends_on={"prism3d": {"condition": "service_healthy"}})
    return {"volumes": {}, "services": {"prism3d": service(), "projects": service(), "filament": filament, "proxy": {}}}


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
                Problem(Rule.APP_WAITS_FOR_POSTGRES, "prism3d"),
                changed(valid, "services", "prism3d", "depends_on", "postgres", to={"condition": "service_healthy"}),
            ),
            (Problem(Rule.FILAMENT_WAITS), without(valid, "services", "filament", "depends_on", "prism3d")),
        ]
        for problem, config in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check_external_database(config, DATABASE), [problem])

    def test_an_external_database_without_projects_runs_three_services(self) -> None:
        valid: dict[str, object] = {"services": {"filament": {}, "prism3d": {}, "proxy": {}}}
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


def full_chart() -> list[object]:
    database = secret("auth", "DATABASE_URL")
    probe = {"exec": {"command": ["true"]}}
    prism3d = {
        "name": "prism3d",
        "image": "printer:alpha",
        "command": ["prism3d"],
        "restartPolicy": "Always",
        "startupProbe": probe,
        "readinessProbe": probe,
        "env": env(
            DATABASE_URL=database,
            PRISM3D_PUBLIC_URL=URL,
            PRISM3D_BIND="127.0.0.1:8082",
            PRISM3D_SESSION_KEY=secret("auth", "PRISM3D_SESSION_KEY"),
        ),
        "volumeMounts": [{"name": "providers", "readOnly": True}, {"name": "staging", "readOnly": True}],
    }
    filament = {
        "name": "filament",
        "image": "filament:alpha",
        "readinessProbe": probe,
        "env": env(
            DATABASE_URL=database, PRISM3D_PUBLIC_URL=URL, FILAMENT_BIND="127.0.0.1:8083", FILAMENT_MODE="bundled"
        ),
    }
    projects = {
        "name": "projects",
        "image": "projects:alpha",
        "readinessProbe": probe,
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
        "initContainers": [prism3d],
        "containers": [filament, projects, proxy, telemetry],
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
PRISM3D = (*POD, "initContainers", 0)
FILAMENT = (*POD, "containers", 0)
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


def pod(containers: list[str], volumes: list[str], env_of: dict[str, list[dict[str, object]]]) -> list[object]:
    def container(name: str) -> dict[str, object]:
        return {"name": name, "env": env_of.get(name, [])}

    spec = {
        "initContainers": [container(containers[0])],
        "containers": [container(name) for name in containers[1:]],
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
