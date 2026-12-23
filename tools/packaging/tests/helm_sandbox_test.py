import json
import unittest
from pathlib import Path
from unittest.mock import patch
from urllib.parse import urlsplit

from tools.packaging.checks import Problem
from tools.packaging.helm_sandbox import (
    Cluster,
    Images,
    Rule,
    check_http,
    check_images,
    check_inventory,
    check_schema,
    databases,
    images,
    platform,
    values,
)
from tools.process import ToolError

LOCAL = Images("prism3d:alpha", "filament:alpha", "projects:alpha")


class Arguments(unittest.TestCase):
    def test_a_cluster_is_created_only_when_asked_with_all_three_images(self) -> None:
        self.assertEqual(images(["--create-kind", "prism3d:alpha", "filament:alpha", "projects:alpha"]), LOCAL)

    def test_anything_else_is_a_usage_error(self) -> None:
        for argv in ([], ["prism3d:alpha", "filament:alpha", "projects:alpha"], ["--create-kind", "prism3d:alpha"]):
            with self.subTest(argv=argv), self.assertRaises(ValueError):
                images(argv)

    def test_explicit_local_tags_are_accepted(self) -> None:
        self.assertEqual(check_images(LOCAL), [])

    def test_latest_empty_and_untagged_images_are_refused_by_name(self) -> None:
        self.assertEqual(
            check_images(Images("prism3d:latest", "filament:", "projects")),
            [
                Problem(Rule.NOT_EXPLICIT, "prism3d:latest"),
                Problem(Rule.NOT_EXPLICIT, "filament:"),
                Problem(Rule.MISSING_TAG, "projects"),
            ],
        )
        self.assertEqual(check_images(Images("", "filament:alpha", "projects:alpha")), [Problem(Rule.NOT_EXPLICIT, "")])

    def test_a_registry_port_is_not_a_tag(self) -> None:
        local = "localhost:5000/"
        self.assertEqual(
            check_images(Images(local + "prism3d", local + "filament:alpha", local + "projects:latest")),
            [Problem(Rule.MISSING_TAG, local + "prism3d"), Problem(Rule.NOT_EXPLICIT, local + "projects:latest")],
        )

    def test_only_the_local_architecture_is_imported(self) -> None:
        self.assertEqual(platform("aarch64"), "linux/arm64")
        self.assertEqual(platform("arm64"), "linux/arm64")
        self.assertEqual(platform("x86_64"), "linux/amd64")
        with self.assertRaises(ToolError):
            platform("riscv64")


class Install(unittest.TestCase):
    def test_the_workshop_installs_mounted_filament_without_a_third_image(self) -> None:
        self.assertEqual(
            values("prism3d", LOCAL),
            "existingSecret=original,settingsKeySecret=settings,publicUrl=https://prism3d.example.org,"
            "image=prism3d:alpha,projects.image=projects:alpha,"
            "projects.settingsKeySecret=storage",
        )

    def test_standalone_filament_is_installed_with_only_its_image(self) -> None:
        self.assertEqual(
            values("filament", LOCAL),
            "existingSecret=original,settingsKeySecret=settings,publicUrl=https://filament.example.org,image=filament:alpha",
        )

    def test_workshop_secrets_target_distinct_database_releases_and_rotate_host_history(self) -> None:
        cluster = Cluster("test", Path(), {})
        with (
            patch("tools.packaging.helm_sandbox.secrets.token_hex", side_effect=map(str, range(1, 10))),
            patch("tools.packaging.helm_sandbox.secrets.token_bytes", return_value=b"0" * 32),
            patch.object(cluster, "secret") as write,
        ):
            cluster.credentials("prism3d")
        secrets = {name: content for (_, name, _, content), _ in write.call_args_list}
        for phase in ("original", "restored"):
            with self.subTest(phase=phase):
                env = dict(line.split("=", 1) for line in secrets[phase].splitlines())
                host = urlsplit(env["DATABASE_URL"])
                filament = urlsplit(env["PRISM3D_FILAMENT_DATABASE_URL"])
                production = urlsplit(env["PRISM3D_PRODUCTION_DATABASE_URL"])
                projects = urlsplit(env["PRISM3D_PROJECTS_DATABASE_URL"])
                self.assertEqual((host.hostname, host.username, host.path), (f"db-{phase}", "prism3d", "/prism3d"))
                self.assertEqual(
                    (filament.hostname, filament.username, filament.path),
                    (f"db-filament-{phase}", "filament", "/filament"),
                )
                self.assertEqual(
                    (production.hostname, production.username, production.path),
                    (f"db-production-{phase}", "production", "/production"),
                )
                self.assertEqual(
                    (projects.hostname, projects.username, projects.path),
                    (f"db-projects-{phase}", "projects", "/projects"),
                )
                self.assertEqual(len({host.password, filament.password, projects.password, production.password}), 4)
                self.assertEqual(host.password, secrets["db"].splitlines()[0].split("=", 1)[1])
                self.assertEqual(filament.password, secrets["filament-db"].splitlines()[0].split("=", 1)[1])
                self.assertEqual(projects.password, secrets["projects-db"].splitlines()[0].split("=", 1)[1])
                self.assertEqual(production.password, secrets["production-db"].splitlines()[0].split("=", 1)[1])
        original, restored = [
            dict(line.split("=", 1) for line in secrets[phase].splitlines())["PRISM3D_HOST_GRANT_HISTORY"]
            for phase in ("original", "restored")
        ]
        self.assertNotEqual(original, restored)

    def test_standalone_uses_its_own_namespace_and_a_single_database(self) -> None:
        cluster = Cluster("test", Path(), {})
        with patch.object(cluster, "secret") as write:
            cluster.credentials("filament")
        self.assertEqual({args[0] for args, _ in write.call_args_list}, {"filament"})
        secrets = {name: content for (_, name, _, content), _ in write.call_args_list}
        self.assertEqual(secrets.keys(), {"original", "restored", "db", "settings"})
        env = dict(line.split("=", 1) for line in secrets["restored"].splitlines())
        self.assertEqual(env.keys(), {"DATABASE_URL", "PRISM3D_SESSION_KEY"})
        database = urlsplit(env["DATABASE_URL"])
        self.assertEqual(
            (database.hostname, database.username, database.path), ("db-restored", "filament", "/filament")
        )

    def test_each_database_has_only_its_own_tables(self) -> None:
        host, mounted, projects, production = databases("prism3d")
        (standalone,) = databases("filament")
        self.assertEqual(check_schema(host, "t|t|f|f|f|f|f|f|f|f\n"), [])
        self.assertEqual(check_schema(production, "f|t|f|f|f|f|f|f|f|t\n"), [])
        self.assertEqual(check_schema(projects, "f|f|t|t|f|f|f|f|f|f\n"), [])
        self.assertEqual(check_schema(mounted, "f|f|f|f|t|t|t|t|t|f\n"), [])
        self.assertEqual(check_schema(standalone, "f|f|f|f|t|t|t|t|t|f\n"), [])

    def test_a_peer_table_without_peer_history_still_breaks_isolation(self) -> None:
        host, mounted, projects, production = databases("prism3d")
        self.assertEqual(check_schema(host, "t|t|t|f|f|f|f|f|f|f\n"), [Problem(Rule.SCHEMA, "prism3d")])
        self.assertEqual(check_schema(production, "f|t|f|f|f|t|f|f|f|t\n"), [Problem(Rule.SCHEMA, "production")])
        self.assertEqual(check_schema(projects, "f|f|t|t|f|t|f|f|f|f\n"), [Problem(Rule.SCHEMA, "projects")])
        self.assertEqual(check_schema(mounted, "f|f|t|f|t|t|t|t|t|f\n"), [Problem(Rule.SCHEMA, "filament")])


class Ingress(unittest.TestCase):
    def test_inventory_probe_requires_the_dryer_in_structured_stock(self) -> None:
        self.assertEqual(check_inventory({"places": [{"kind": "dryer", "name": "Recovery dryer"}]}), [])
        self.assertEqual(
            check_inventory({"places": [{"kind": "shelf", "name": "Recovery dryer"}]}), [Problem(Rule.INVENTORY)]
        )
        self.assertEqual(check_inventory({"notice": "Recovery dryer"}), [Problem(Rule.INVENTORY)])

    def test_forged_writes_are_denied_not_unavailable(self) -> None:
        path = "/api/filament/places"
        self.assertEqual(check_http(path, "403", 403), [])
        self.assertEqual(check_http(path, "502", 403), [Problem(Rule.HTTP, f"{path}: HTTP 502, expected 403")])

    def test_projects_is_held_while_filament_is_probed_then_released(self) -> None:
        cluster = Cluster("test", Path(), {})
        held: set[str] = set()
        probes = []

        def kubectl(namespace: str, *args: str) -> None:
            self.assertEqual(namespace, "prism3d")
            if args[0] == "patch":
                patch_spec = json.loads(args[-1])
                held.update(container["name"] for container in patch_spec["spec"]["template"]["spec"]["containers"])
            if args[0] == "exec" and args[-2:] == ("touch", "/tmp/start"):
                held.remove(args[args.index("-c") + 1])

        def probe(product: str, workload: str, phase: str) -> None:
            probes.append((product, workload, phase, set(held)))

        with (
            patch.object(cluster, "kubectl", side_effect=kubectl),
            patch.object(cluster, "status"),
            patch.object(cluster, "probe", side_effect=probe),
        ):
            cluster.check_ingress("prism3d-test-0")
        self.assertEqual(
            probes,
            [("prism3d", "prism3d-test-0", "restored", {"projects"}), ("prism3d", "prism3d-test-0", "restored", set())],
        )


if __name__ == "__main__":
    unittest.main()
