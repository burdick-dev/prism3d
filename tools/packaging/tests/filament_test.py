import unittest
from collections.abc import Mapping

from tools.packaging.checks import Problem
from tools.packaging.filament import (
    EXTERNAL_DATABASES,
    FILAMENT_DATABASE,
    HOST_DATABASE,
    MACHINE_PATHS,
    SESSION_PATHS,
    Forwarded,
    Rule,
    check_chart,
    check_default,
    check_external_database,
    check_forwarded,
    check_settings_key,
    forwarded,
    guide_override,
    proxy_image,
)
from tools.packaging.tests.mutate import added, changed, without
from tools.process import ToolError

SESSION = "standalone-session-key"
KEY = "0123456789abcdef" * 4
KEY_FILE = "/tmp/fixture/key"
PROXY = "caddy:2-alpine"


def default(*, postgres: bool = False) -> dict[str, object]:
    environment = {
        "FILAMENT_MODE": "standalone",
        "FILAMENT_BIND": "0.0.0.0:8080",
        "PRISM3D_PUBLIC_URL": "http://localhost:18080",
        "PRISM3D_SETTINGS_KEY_REPLACE": "false",
        "PRISM3D_SESSION_KEY": SESSION,
        "PRISM3D_HOST_SQLITE_PATH": "/var/lib/filament/database/host.sqlite3",
        "PRISM3D_FILAMENT_SQLITE_PATH": "/var/lib/filament/database/filament.sqlite3",
    }
    volumes: dict[str, object] = {"filament_database": {}}
    networks: dict[str, object] = {}
    stores: dict[str, object] = {}
    if postgres:
        environment["DATABASE_URL"] = "postgres://prism3d@host-postgres/prism3d"
        environment[FILAMENT_DATABASE] = "postgres://filament@postgres/filament"
        volumes |= {"postgres_data": {}, "host_data": {}}
        networks = {"database": {"internal": True}, "host_database": {"internal": True}}
        stores = {
            "postgres": {"volumes": [{"source": "postgres_data"}], "networks": {"database": None}},
            "host-postgres": {"volumes": [{"source": "host_data"}], "networks": {"host_database": None}},
        }
    return {
        "name": "prism3d-filament",
        "networks": networks,
        "volumes": volumes,
        "services": {
            "filament": {
                "build": {"target": "filament"},
                "environment": environment,
                "networks": {"default": None, **dict.fromkeys(networks)},
                "depends_on": {store: {"condition": "service_healthy"} for store in stores},
                "volumes": [{"type": "volume", "source": "filament_database", "target": "/var/lib/filament/database"}],
            },
            **stores,
            "proxy": {
                "image": PROXY,
                "networks": {"default": None},
                "ports": [{"host_ip": "127.0.0.1", "published": "18080"}],
            },
        },
    }


class StandaloneCompose(unittest.TestCase):
    def test_the_package_as_shipped_has_no_problem(self) -> None:
        self.assertEqual(check_default(default(), SESSION), [])

    def test_each_departure_from_the_default_package_is_named(self) -> None:
        valid = default()
        env = ("services", "filament", "environment")
        cases: list[tuple[Rule, object]] = [
            (Rule.PROJECT_NAME, changed(valid, "name", to="workshop")),
            (Rule.SERVICES, changed(valid, "services", "prism3d", to={})),
            (Rule.PRIVATE_PORTS, changed(valid, "services", "filament", "ports", to=[{"published": "8080"}])),
            (Rule.PROXY_NETWORK, changed(valid, "services", "proxy", "networks", "database", to=None)),
            (Rule.PROXY_PORT, changed(valid, "services", "proxy", "ports", 0, "host_ip", to="0.0.0.0")),
            (
                Rule.PROXY_PORT,
                added(valid, "services", "proxy", "ports", item={"host_ip": "127.0.0.1", "published": "18080"}),
            ),
            (Rule.BUILD_TARGET, changed(valid, "services", "filament", "build", "target", to="prism3d")),
            (Rule.NO_SECRETS, changed(valid, "services", "filament", "secrets", to=[{"source": "key"}])),
            (Rule.STANDALONE_MODE, changed(valid, *env, "FILAMENT_MODE", to="bundled")),
            (Rule.PUBLIC_URL, changed(valid, *env, "PRISM3D_PUBLIC_URL", to="https://workshop.example.org")),
            (Rule.SQLITE_PATHS, changed(valid, *env, "PRISM3D_HOST_SQLITE_PATH", to="host.sqlite3")),
            (Rule.SQLITE_VOLUME, changed(valid, "services", "filament", "volumes", 0, "read_only", to=True)),
            (Rule.SQLITE_VOLUME, changed(valid, "volumes", "filament_database", "driver_opts", to={"type": "nfs"})),
            (Rule.WORKSHOP_SETTINGS_KEY, changed(valid, *env, "PRISM3D_SETTINGS_KEY_FILE", to="/workshop/key")),
            (Rule.WORKSHOP_SETTINGS_KEY, changed(valid, *env, "PRISM3D_SETTINGS_KEY_REPLACE", to="true")),
            (Rule.SESSION_KEY, changed(valid, *env, "PRISM3D_SESSION_KEY", to="workshop")),
        ]
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(check_default(config, SESSION), [Problem(rule)])

    def test_the_proxy_image_comes_from_the_compose_package(self) -> None:
        self.assertEqual(proxy_image(default()), PROXY)
        with self.assertRaises(ToolError):
            proxy_image(without(default(), "services", "proxy", "image"))

    def test_both_local_databases_have_a_private_network_and_volume(self) -> None:
        valid = default(postgres=True)
        self.assertEqual(check_default(valid, SESSION, postgres=True), [])
        for service, network in (("postgres", "database"), ("host-postgres", "host_database")):
            for rule, config in (
                (Rule.DATABASE_NETWORK_INTERNAL, without(valid, "networks", network, "internal")),
                (Rule.POSTGRES_VOLUME, changed(valid, "services", service, "volumes", 0, "source", to="scratch")),
                (Rule.POSTGRES_NETWORK, changed(valid, "services", service, "networks", "default", to=None)),
            ):
                with self.subTest(service=service, rule=rule):
                    self.assertEqual(check_default(config, SESSION, postgres=True), [Problem(rule, service)])

    def test_sqlite_mode_does_not_pass_a_blank_host_url(self) -> None:
        changed_url = changed(default(), "services", "filament", "environment", "DATABASE_URL", to="")
        self.assertEqual(check_default(changed_url, SESSION), [Problem(Rule.DATABASE_URL, "host-postgres")])

    def test_external_databases_remove_both_stores_and_reach_filament(self) -> None:
        valid: dict[str, object] = {
            "volumes": {},
            "services": {
                "filament": {
                    "environment": {
                        "DATABASE_URL": EXTERNAL_DATABASES[HOST_DATABASE],
                        FILAMENT_DATABASE: EXTERNAL_DATABASES[FILAMENT_DATABASE],
                    }
                },
                "proxy": {},
            },
        }
        self.assertEqual(check_external_database(valid), [])
        cases = [
            (Problem(Rule.SERVICES), changed(valid, "services", "host-postgres", to={})),
            (Problem(Rule.POSTGRES_VOLUME_REMOVED, "postgres"), changed(valid, "volumes", "postgres_data", to={})),
            (
                Problem(Rule.DATABASE_URL),
                changed(
                    valid,
                    "services",
                    "filament",
                    "environment",
                    FILAMENT_DATABASE,
                    to=EXTERNAL_DATABASES[HOST_DATABASE],
                ),
            ),
        ]
        for problem, config in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check_external_database(config), [problem])


def with_settings_key(replace: str) -> dict[str, object]:
    environment = {
        "PRISM3D_SETTINGS_KEY_FILE": "/run/secrets/filament-settings-key",
        "PRISM3D_SETTINGS_KEY_REPLACE": replace,
        "PRISM3D_SESSION_KEY": SESSION,
    }
    return {
        "secrets": {"filament-settings-key": {"file": KEY_FILE}},
        "services": {
            "filament": {"secrets": [{"source": "filament-settings-key"}], "environment": environment},
            "postgres": {},
            "proxy": {"volumes": [{"target": "/etc/caddy/Caddyfile"}], "environment": {}},
        },
    }


class SettingsKeyOverride(unittest.TestCase):
    def test_the_override_is_copied_from_the_guide_up_to_the_end_of_its_code_block(self) -> None:
        guide = "Intro\n```yaml\n# filament-settings.yaml\nservices:\n  filament: {}\n```\nMore\n```\nother\n```\n"
        self.assertEqual(guide_override(guide), "# filament-settings.yaml\nservices:\n  filament: {}\n")

    def test_a_guide_without_the_override_stops_the_check(self) -> None:
        with self.assertRaises(ToolError):
            guide_override("# Standalone Filament\n")

    def test_the_key_stays_in_its_file_and_reaches_only_filament(self) -> None:
        for replace in ("false", "true"):
            with self.subTest(replace=replace):
                self.assertEqual(check_settings_key(with_settings_key(replace), KEY, KEY_FILE, replace, SESSION), [])

    def test_each_way_the_key_could_leak_or_miss_filament_is_named(self) -> None:
        valid = with_settings_key("true")
        env = ("services", "filament", "environment")
        cases: list[tuple[Rule, object]] = [
            (Rule.KEY_IN_CONFIGURATION, changed(valid, "services", "postgres", "environment", to={"NOTE": KEY})),
            (Rule.KEY_SECRET_FILE, changed(valid, "secrets", "filament-settings-key", "file", to="/workshop/key")),
            (
                Rule.KEY_ONLY_FOR_FILAMENT,
                changed(valid, "services", "proxy", "secrets", to=[{"source": "filament-settings-key"}]),
            ),
            (
                Rule.KEY_ONLY_FOR_FILAMENT,
                changed(valid, "services", "proxy", "environment", "PRISM3D_SETTINGS_KEY_FILE", to="/run/secrets/key"),
            ),
            (Rule.PROXY_MOUNTS, added(valid, "services", "proxy", "volumes", item={"target": "/run/secrets/key"})),
            (Rule.KEY_MOUNTED, changed(valid, "services", "filament", "secrets", to=[])),
            (Rule.KEY_MOUNTED, changed(valid, *env, "PRISM3D_SETTINGS_KEY_FILE", to=KEY_FILE)),
            (Rule.KEY_REPLACEMENT, changed(valid, *env, "PRISM3D_SETTINGS_KEY_REPLACE", to="false")),
            (Rule.SESSION_KEY, changed(valid, *env, "PRISM3D_SESSION_KEY", to="workshop")),
        ]
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(check_settings_key(config, KEY, KEY_FILE, "true", SESSION), [Problem(rule)])


def variable(name: str, value: str) -> dict[str, object]:
    return {"name": name, "value": value}


def secret(name: str) -> dict[str, object]:
    return {"name": name, "valueFrom": {"secretKeyRef": {"name": "filament-auth", "key": name}}}


def chart(options: Mapping[str, object]) -> list[object]:
    env = [
        variable("FILAMENT_BIND", "127.0.0.1:8080"),
        variable("FILAMENT_MODE", "standalone"),
        variable("PRISM3D_PUBLIC_URL", "https://filament.example.org"),
        variable("PRISM3D_HOST_SQLITE_PATH", "/var/lib/filament/database/host.sqlite3"),
        variable("PRISM3D_FILAMENT_SQLITE_PATH", "/var/lib/filament/database/filament.sqlite3"),
        secret("PRISM3D_SESSION_KEY"),
    ]
    mounts: list[dict[str, object]] = []
    volumes: list[dict[str, object]] = [{"name": "ingress"}]
    if "providersSecret" in options:
        env.append(variable("PRISM3D_PROVIDERS_FILE", "/run/filament/providers/providers.toml"))
        mounts.append({"name": "providers", "readOnly": True, "mountPath": "/run/filament/providers"})
        volumes.append({"name": "providers", "secret": {"secretName": options["providersSecret"]}})
    if "settingsKeySecret" in options:
        env.append(variable("PRISM3D_SETTINGS_KEY_FILE", "/run/filament/settings/key"))
        mounts.append({"name": "settings-key", "readOnly": True, "mountPath": "/run/filament/settings"})
        items = [{"key": "key", "path": "key"}]
        volumes.append({"name": "settings-key", "secret": {"secretName": options["settingsKeySecret"], "items": items}})
    if options.get("settingsKeyReplace"):
        env.append(variable("PRISM3D_SETTINGS_KEY_REPLACE", "true"))
    mounts.append({"name": "filament-databases", "mountPath": "/var/lib/filament/database", "subPath": "private"})
    volumes.append({"name": "filament-databases", "persistentVolumeClaim": {"claimName": "filament-sandbox-databases"}})
    filament = {"name": "filament", "image": "filament:alpha", "env": env, "volumeMounts": mounts}
    proxy = {
        "name": "proxy",
        "image": PROXY,
        "volumeMounts": [{"name": "ingress"}],
        "env": [variable("FILAMENT_UPSTREAM", "127.0.0.1:8080")],
    }
    pod = {
        "containers": [filament, proxy],
        "volumes": volumes,
        "securityContext": {"fsGroup": 10001, "fsGroupChangePolicy": "OnRootMismatch"},
        "initContainers": [
            {
                "name": "filament-database-directory",
                "image": "filament:alpha",
                "command": ["install", "-d", "-m", "0700", "/database/private"],
                "securityContext": {"runAsUser": 10001, "runAsGroup": 10001, "allowPrivilegeEscalation": False},
                "volumeMounts": [{"name": "filament-databases", "mountPath": "/database"}],
            }
        ],
    }
    return [
        {"kind": "ConfigMap", "data": {"Caddyfile": "policy"}},
        {"kind": "Service", "spec": {"type": "ClusterIP", "ports": [{"targetPort": "proxy"}]}},
        {
            "kind": "Deployment",
            "metadata": {"name": "filament-sandbox"},
            "spec": {"replicas": 1, "strategy": {"type": "Recreate"}, "template": {"spec": pod}},
        },
        {
            "kind": "PersistentVolumeClaim",
            "metadata": {
                "name": "filament-sandbox-databases",
                "annotations": {"helm.sh/resource-policy": "keep"},
            },
            "spec": {"accessModes": ["ReadWriteOnce"], "resources": {"requests": {"storage": "1Gi"}}},
        },
    ]


EVERYTHING: dict[str, object] = {
    "providersSecret": "providers",
    "settingsKeySecret": "filament-settings",
    "settingsKeyReplace": True,
}
POD = (2, "spec", "template", "spec")
FILAMENT = (*POD, "containers", 0)
PROXY_CONTAINER = (*POD, "containers", 1)


class StandaloneChart(unittest.TestCase):
    def check(self, rendered: object, options: Mapping[str, object]) -> list[Problem]:
        assert isinstance(rendered, list)
        return check_chart(rendered, options, "policy", PROXY)

    def test_the_chart_matches_whichever_optional_secrets_are_named(self) -> None:
        for options in ({}, {"providersSecret": "providers"}, {"settingsKeySecret": "filament-settings"}, EVERYTHING):
            with self.subTest(options=options):
                self.assertEqual(self.check(chart(options), options), [])

    def test_each_departure_from_the_chart_is_named(self) -> None:
        valid = chart({})
        cases: list[tuple[Rule, object]] = [
            (Rule.INGRESS_POLICY, changed(valid, 0, "data", "Caddyfile", to="edited")),
            (Rule.SERVICE, changed(valid, 1, "spec", "type", to="NodePort")),
            (Rule.SERVICE, changed(valid, 1, "spec", "ports", 0, "targetPort", to=8080)),
            (Rule.CONTAINERS, added(valid, *POD, "containers", item={"name": "telemetry"})),
            (Rule.PROXY_IMAGE, changed(valid, *PROXY_CONTAINER, "image", to="caddy:latest")),
            (Rule.PROXY_MOUNTS, added(valid, *PROXY_CONTAINER, "volumeMounts", item={"name": "settings-key"})),
            (Rule.PROXY_UPSTREAM, added(valid, *PROXY_CONTAINER, "env", item=variable("PRISM3D_SESSION_KEY", "key"))),
            (Rule.LOOPBACK_BIND, changed(valid, *FILAMENT, "env", 0, "value", to="0.0.0.0:8080")),
            (Rule.PUBLIC_URL, changed(valid, *FILAMENT, "env", 2, "value", to="http://localhost:18080")),
            (Rule.AUTH_SECRET, changed(valid, *FILAMENT, "env", 5, to=variable("PRISM3D_SESSION_KEY", "inline"))),
        ]
        for rule, rendered in cases:
            with self.subTest(rule=rule):
                self.assertEqual(self.check(rendered, {}), [Problem(rule)])

    def test_sqlite_owners_need_distinct_paths_and_a_private_persistent_mount(self) -> None:
        valid = chart({})
        cases = (
            (
                Problem(Rule.CHART_DATABASE, "filament"),
                changed(valid, *FILAMENT, "env", 4, "value", to="/var/lib/filament/database/host.sqlite3"),
            ),
            (Problem(Rule.CHART_DATABASE, "filament"), added(valid, *FILAMENT, "env", item=secret(FILAMENT_DATABASE))),
            (Problem(Rule.CHART_SQLITE_CLAIM), without(valid, 3)),
            (Problem(Rule.CHART_SQLITE_CLAIM), without(valid, 3, "metadata", "annotations")),
            (Problem(Rule.CHART_SQLITE_CLAIM), without(valid, *FILAMENT, "volumeMounts", 0, "subPath")),
            (Problem(Rule.CHART_SQLITE_INIT), changed(valid, *POD, "initContainers", 0, "command", 3, to="0770")),
        )
        for problem, rendered in cases:
            with self.subTest(problem=problem):
                self.assertEqual(self.check(rendered, {}), [problem])

    def test_an_optional_secret_appears_only_when_it_is_named(self) -> None:
        both = {"providersSecret": "providers", "settingsKeySecret": "filament-settings"}
        cases: list[tuple[Rule, object, Mapping[str, object]]] = [
            (Rule.PROVIDERS, chart({"providersSecret": "providers"}), {}),
            (Rule.PROVIDERS, chart({}), {"providersSecret": "providers"}),
            (Rule.PROVIDERS, chart({"providersSecret": "other"}), {"providersSecret": "providers"}),
            (Rule.SETTINGS_KEY, chart({"settingsKeySecret": "filament-settings"}), {}),
            (Rule.SETTINGS_KEY, chart({}), {"settingsKeySecret": "filament-settings"}),
            (Rule.SETTINGS_KEY, changed(chart(both), *FILAMENT, "volumeMounts", 1, "readOnly", to=False), both),
            (Rule.KEY_REPLACEMENT, chart(EVERYTHING), both),
            (Rule.KEY_REPLACEMENT, chart(both), EVERYTHING),
        ]
        for rule, rendered, options in cases:
            with self.subTest(rule=rule, options=options):
                self.assertEqual(self.check(rendered, options), [Problem(rule)])


def passed_on(cookie: str) -> Forwarded:
    return Forwarded("", "", "", "127.0.0.1", "192.0.2.1, 192.0.2.2", "Bearer test", cookie)


def observed() -> dict[str, Forwarded | None]:
    session = dict.fromkeys(SESSION_PATHS, passed_on("prism3d_session=test"))
    return {**session, **dict.fromkeys(MACHINE_PATHS, passed_on(""))}


class Ingress(unittest.TestCase):
    def test_the_echo_is_read_as_one_set_of_headers_per_path(self) -> None:
        echo = "/login\t|||127.0.0.1|192.0.2.1, 192.0.2.2|Bearer test|prism3d_session=test\n/spoolman\tgarbled\n"
        self.assertEqual(forwarded(echo), {"/login": passed_on("prism3d_session=test"), "/spoolman": None})

    def test_forged_identity_is_dropped_and_only_session_paths_keep_the_cookie(self) -> None:
        self.assertEqual(check_forwarded(observed()), [])

    def test_a_forged_role_reaching_filament_is_reported_for_its_path(self) -> None:
        forged = Forwarded("", "admin", "", "127.0.0.1", "192.0.2.1, 192.0.2.2", "Bearer test", "prism3d_session=test")
        self.assertEqual(
            check_forwarded({**observed(), "/filament": forged}), [Problem(Rule.FORWARDED_HEADERS, "/filament")]
        )

    def test_a_session_cookie_on_a_machine_path_is_reported(self) -> None:
        leaked = {**observed(), "/spoolman": passed_on("prism3d_session=test")}
        self.assertEqual(check_forwarded(leaked), [Problem(Rule.FORWARDED_HEADERS, "/spoolman")])

    def test_a_path_the_proxy_did_not_answer_is_reported(self) -> None:
        unanswered = observed()
        del unanswered["/api/filament/v1"]
        self.assertEqual(check_forwarded(unanswered), [Problem(Rule.FORWARDED_HEADERS, "/api/filament/v1")])


if __name__ == "__main__":
    unittest.main()
