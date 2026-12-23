import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.packaging.checks import Problem
from tools.packaging.owner_schema import OWNER_TABLES
from tools.packaging.recovery import (
    HOST,
    MACHINES,
    STANDALONE,
    WITHOUT_PROJECTS,
    WITHOUT_WORKFLOW,
    WORKSHOP,
    Images,
    Rule,
    Run,
    check_denied,
    check_empty,
    check_inventory,
    check_isolation,
    check_migration_dependencies,
    check_refusal,
    check_unused,
    images,
    labels,
)
from tools.packaging.tests.mutate import added, changed, without
from tools.process import ToolError

PROJECT = "prism3d-check-workshop-0123"


def isolated() -> dict[str, object]:
    def built() -> dict[str, object]:
        return {
            "build": {"target": "prism3d"},
            "environment": {
                "DATABASE_URL": "postgres://prism3d@postgres/prism3d",
                "PRISM3D_MACHINES_DATABASE_URL": "postgres://machines@machines-postgres/machines",
                "PRISM3D_FILAMENT_DATABASE_URL": "postgres://filament@filament-postgres/filament",
                "PRISM3D_PRODUCTION_DATABASE_URL": "postgres://production@production-postgres/production",
            },
            "networks": dict.fromkeys(("database", "machines_database", "filament_database", "production_database")),
        }

    return {
        "name": PROJECT,
        "networks": {
            name: {"name": f"{PROJECT}_{name}", "internal": True}
            for name in (
                "default",
                "database",
                "machines_database",
                "filament_database",
                "projects_database",
                "production_database",
            )
        },
        "volumes": {
            name: {"name": f"{PROJECT}_{name}"}
            for name in ("postgres_data", "machines_data", "filament_data", "projects_data", "production_data")
        },
        "services": {
            "filament-postgres": postgres("filament", "filament_data", "filament_database"),
            "machines-postgres": postgres("machines", "machines_data", "machines_database"),
            "postgres": postgres("prism3d", "postgres_data", "database"),
            "prism3d": built(),
            "production-postgres": postgres("production", "production_data", "production_database"),
            "project-storage-init": {"network_mode": "none"},
            "projects": {
                "build": {"target": "projects"},
                "environment": {"DATABASE_URL": "postgres://projects@projects-postgres/projects"},
                "networks": {"default": None, "projects_database": None},
            },
            "projects-postgres": postgres("projects", "projects_data", "projects_database"),
            "proxy": {"ports": []},
            "rustfs": {},
            "workshop-schema": built(),
        },
    }


def postgres(owner: str, volume: str, network: str) -> dict[str, object]:
    data = {"type": "volume", "source": volume, "target": "/var/lib/postgresql/data", "volume": {}}
    return {
        "environment": {"POSTGRES_USER": owner, "POSTGRES_DB": owner},
        "volumes": [data],
        "networks": {network: None},
    }


class Isolation(unittest.TestCase):
    def test_a_package_confined_to_its_own_project_has_no_problem(self) -> None:
        self.assertEqual(check_isolation(isolated(), PROJECT, WORKSHOP), [])

    def test_each_way_the_run_could_touch_something_else_is_named(self) -> None:
        valid = isolated()
        cases: list[tuple[Problem, object]] = [
            (Problem(Rule.PROJECT_NAME), changed(valid, "name", to="prism3d")),
            (Problem(Rule.SERVICES), without(valid, "services", "proxy")),
            (Problem(Rule.PUBLISHED, "proxy"), added(valid, "services", "proxy", "ports", item={"published": "8080"})),
            (Problem(Rule.PUBLISHED, "proxy"), changed(valid, "services", "proxy", "network_mode", to="host")),
            (Problem(Rule.NETWORK_INTERNAL), without(valid, "networks", "default", "internal")),
            (Problem(Rule.SHARED_RESOURCE, "default"), changed(valid, "networks", "default", "external", to=True)),
            (
                Problem(Rule.SHARED_RESOURCE, "postgres_data"),
                changed(valid, "volumes", "postgres_data", "name", to="prism3d_postgres_data"),
            ),
            (
                Problem(Rule.POSTGRES_VOLUME, "postgres"),
                changed(valid, "services", "postgres", "volumes", 0, "type", to="tmpfs"),
            ),
            (
                Problem(Rule.APP_SOURCE, "prism3d"),
                changed(valid, "services", "prism3d", "image", to="prism3d:published"),
            ),
            (
                Problem(Rule.APP_SOURCE, "prism3d"),
                changed(valid, "services", "prism3d", "environment", "DATABASE_URL", to="postgres://db.example.org/x"),
            ),
            (
                Problem(Rule.APP_SOURCE, "workshop-schema"),
                changed(
                    valid,
                    "services",
                    "workshop-schema",
                    "environment",
                    "DATABASE_URL",
                    to="postgres://db.example.org/x",
                ),
            ),
        ]
        for problem, config in cases:
            with self.subTest(problem=problem):
                self.assertEqual(check_isolation(config, PROJECT, WORKSHOP), [problem])

    def test_workshop_rejects_an_extra_legacy_filament_service(self) -> None:
        config = changed(isolated(), "services", "filament", to={})
        self.assertEqual(check_isolation(config, PROJECT, WORKSHOP), [Problem(Rule.SERVICES)])

    def test_filament_needs_its_own_database_role_and_volume(self) -> None:
        valid = isolated()
        cases = [
            (
                Rule.POSTGRES_VOLUME,
                changed(valid, "services", "filament-postgres", "volumes", 0, "source", to="postgres_data"),
            ),
            (
                Rule.POSTGRES_IDENTITY,
                changed(valid, "services", "filament-postgres", "environment", "POSTGRES_USER", to="prism3d"),
            ),
        ]
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(check_isolation(config, PROJECT, WORKSHOP), [Problem(rule, "filament-postgres")])

    def test_filament_postgres_is_private_to_its_two_consumers(self) -> None:
        valid = isolated()
        for config in (
            without(valid, "networks", "filament_database", "internal"),
            without(valid, "services", "workshop-schema", "networks", "filament_database"),
            changed(valid, "services", "proxy", "networks", to={"filament_database": None}),
            changed(valid, "services", "filament-postgres", "networks", "default", to=None),
        ):
            with self.subTest(config=config):
                self.assertEqual(
                    check_isolation(config, PROJECT, WORKSHOP), [Problem(Rule.OWNER_NETWORK, "filament-postgres")]
                )

    def test_both_workshop_consumers_must_use_filaments_database(self) -> None:
        for app in ("prism3d", "workshop-schema"):
            with self.subTest(app=app):
                config = changed(
                    isolated(),
                    "services",
                    app,
                    "environment",
                    "PRISM3D_FILAMENT_DATABASE_URL",
                    to="postgres://prism3d@postgres/prism3d",
                )
                self.assertEqual(check_isolation(config, PROJECT, WORKSHOP), [Problem(Rule.APP_SOURCE, app)])

    def test_production_database_is_not_reachable_from_projects(self) -> None:
        leaked = changed(isolated(), "services", "projects", "networks", "production_database", to=None)
        self.assertEqual(
            check_isolation(leaked, PROJECT, WORKSHOP), [Problem(Rule.OWNER_NETWORK, "production-postgres")]
        )

    def test_standalone_keeps_only_host_and_filament_databases(self) -> None:
        standalone = {
            "name": PROJECT,
            "networks": {
                name: {"name": f"{PROJECT}_{name}", "internal": True}
                for name in ("default", "database", "host_database")
            },
            "volumes": {name: {"name": f"{PROJECT}_{name}"} for name in ("postgres_data", "host_data")},
            "services": {
                "filament": {
                    "build": {"target": "filament"},
                    "environment": {
                        "DATABASE_URL": "postgres://prism3d@host-postgres/prism3d",
                        "PRISM3D_FILAMENT_DATABASE_URL": "postgres://filament@postgres/filament",
                    },
                    "networks": {"database": None, "host_database": None},
                },
                "postgres": postgres("filament", "postgres_data", "database"),
                "host-postgres": postgres("prism3d", "host_data", "host_database"),
                "proxy": {},
            },
        }
        self.assertEqual(check_isolation(standalone, PROJECT, STANDALONE), [])

    def test_anything_already_under_the_project_name_refuses_the_run(self) -> None:
        self.assertEqual(check_unused("", "\n", "", ""), [])
        self.assertEqual(check_unused("", "0123abcd\n", "", ""), [Problem(Rule.REUSED)])


class Arguments(unittest.TestCase):
    def test_no_arguments_builds_the_images(self) -> None:
        self.assertIsNone(images([]))

    def test_three_local_images_are_reused(self) -> None:
        self.assertEqual(
            images(["--images", "prism3d:alpha", "filament:alpha", "projects:alpha"]),
            Images("prism3d:alpha", "filament:alpha", "projects:alpha"),
        )

    def test_any_other_arguments_are_a_usage_error(self) -> None:
        for argv in (["--images", "prism3d:alpha"], ["prism3d:alpha", "filament:alpha"], ["--images", "a", "b"]):
            with self.subTest(argv=argv), self.assertRaises(ValueError):
                images(argv)


def stock(place: str = "A1B", spool: str = "S1234", grams: int = 417) -> dict[str, object]:
    spools = [{"code": spool, "starting_grams": grams, "remaining_grams": 417}]
    return {"places": [{"name": "Recovery shelf", "code": place, "spools": spools}], "not_placed": []}


class Verification(unittest.TestCase):
    def test_migration_only_startup_prepares_the_workshop_databases_without_a_server(self) -> None:
        reduced = "filament-postgres\npostgres\nmachines-postgres\nworkshop-schema\n"
        full = reduced + "production-postgres\n"
        self.assertEqual(check_migration_dependencies(WORKSHOP, full), [])
        self.assertEqual(check_migration_dependencies(WITHOUT_PROJECTS, reduced), [])
        self.assertEqual(check_migration_dependencies(WITHOUT_WORKFLOW, reduced), [])
        problem = [Problem(Rule.MIGRATION_DEPENDENCIES)]
        self.assertEqual(check_migration_dependencies(WORKSHOP, full + "prism3d\n"), problem)
        self.assertEqual(check_migration_dependencies(WORKSHOP, reduced), problem)
        self.assertEqual(check_migration_dependencies(WORKSHOP, full + "projects-postgres\n"), problem)
        self.assertEqual(check_migration_dependencies(WITHOUT_PROJECTS, full), problem)

    def test_only_a_forbidden_answer_shows_the_write_was_denied(self) -> None:
        self.assertEqual(check_denied("403"), [])
        self.assertEqual(check_denied("201"), [Problem(Rule.WRITE_ALLOWED, "HTTP 201")])
        self.assertEqual(check_denied("502"), [Problem(Rule.WRITE_ALLOWED, "HTTP 502")])

    def test_a_clean_install_has_an_empty_inventory(self) -> None:
        self.assertEqual(check_empty({"places": [], "not_placed": []}), [])
        self.assertEqual(check_empty(stock()), [Problem(Rule.INVENTORY_NOT_EMPTY)])

    def test_the_seeded_shelf_and_spool_carry_their_label_codes(self) -> None:
        self.assertEqual(labels(stock()), ("A1B", "S1234"))

    def test_a_missing_weight_or_label_is_not_the_seeded_inventory(self) -> None:
        self.assertIsNone(labels(stock(grams=0)))
        self.assertIsNone(labels(stock(place="")))
        self.assertIsNone(labels(stock(spool="S12")))
        self.assertIsNone(labels({"places": [], "not_placed": []}))

    def test_the_inventory_survives_each_stage_with_the_same_labels(self) -> None:
        self.assertEqual(check_inventory(stock(), None), [])
        self.assertEqual(check_inventory(stock(), ("A1B", "S1234")), [])

    def test_lost_inventory_and_reassigned_labels_are_reported(self) -> None:
        self.assertEqual(check_inventory({"places": [], "not_placed": []}, None), [Problem(Rule.INVENTORY_CHANGED)])
        self.assertEqual(check_inventory(stock(spool="S9999"), ("A1B", "S1234")), [Problem(Rule.LABELS_CHANGED)])

    def test_filament_must_exit_one_for_the_stated_reason(self) -> None:
        self.assertEqual(
            check_refusal(1, "Error: FILAMENT_MODE must be bundled or standalone", "invalid", "FILAMENT_MODE must be"),
            [],
        )

    def test_a_timeout_or_another_failure_is_not_a_refusal(self) -> None:
        reason = "database migration failed: migration"
        cases = [(124, f"{reason} 3 was previously applied"), (1, "connection refused"), (0, reason)]
        for status, said in cases:
            with self.subTest(status=status):
                self.assertEqual(
                    check_refusal(status, said, "bundled", reason), [Problem(Rule.START_ACCEPTED, "bundled")]
                )


class WorkshopRecovery(unittest.TestCase):
    def test_starting_the_app_is_gated_on_all_mounted_schemas(self) -> None:
        self.assertTrue(self.start_workshop())

    def test_an_unmigrated_filament_database_stops_the_app_from_starting(self) -> None:
        with self.assertRaises(ToolError):
            self.start_workshop(unmigrated="filament-postgres")

    def test_an_unmigrated_machines_database_stops_the_app_from_starting(self) -> None:
        with self.assertRaises(ToolError):
            self.start_workshop(unmigrated=MACHINES.service)

    def test_an_unmigrated_production_database_stops_the_app_from_starting(self) -> None:
        with self.assertRaises(ToolError):
            self.start_workshop(unmigrated="production-postgres")

    def start_workshop(self, *, unmigrated: str = "") -> bool:
        apps_started = False
        checked: set[str] = set()
        stores = {db.service: db.name for db in WORKSHOP.schema_databases}

        def compose(*args: str, stdin: str | None = None) -> str:
            nonlocal apps_started
            self.assertIsNone(stdin)
            if args == ("ps", "--all", "--services"):
                return "\n".join(WORKSHOP.services if apps_started else {*stores, "workshop-schema"})
            if args[:2] == ("exec", "-T"):
                service = args[2]
                if args[-1].startswith("SELECT version,"):
                    return f"1|t|{'a' * 96}\n"
                checked.add(service)
                return "" if service == unmigrated else "\n".join(OWNER_TABLES[stores[service]] | {"_sqlx_migrations"})
            if args[0] == "up" and "workshop-schema" not in args:
                self.assertEqual(checked, {HOST.service, MACHINES.service, "filament-postgres", "production-postgres"})
                apps_started = True
            return ""

        with TemporaryDirectory() as tmp:
            project = Run(WORKSHOP, "unix:///test", Path(tmp))
            with patch.object(project, "do", side_effect=compose):
                project.clean_install()
        return apps_started


if __name__ == "__main__":
    unittest.main()
