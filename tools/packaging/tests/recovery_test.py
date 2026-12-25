import sqlite3
import tarfile
import unittest
from contextlib import closing
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.packaging.checks import Problem
from tools.packaging.owner_schema import OWNER_TABLES
from tools.packaging.recovery import (
    Images,
    Rule,
    Run,
    check_denied,
    check_empty,
    check_inventory,
    check_migration_dependencies,
    check_refusal,
    check_unused,
    copy_sqlite_files,
    default_library,
    images,
    labels,
    sqlite_owner,
)
from tools.packaging.recovery_layout import (
    HOST,
    MACHINES,
    MIXED,
    MOUNTED,
    POSTGRES_STANDALONE,
    POSTGRES_WORKSHOP,
    WITHOUT_PROJECTS,
    WITHOUT_WORKFLOW,
    WORKSHOP,
    IsolationRule,
    check_isolation,
)
from tools.packaging.tests.mutate import added, changed, without
from tools.process import ROOT, ToolError

PROJECT = "prism3d-check-workshop-0123"


def isolated() -> dict[str, object]:
    def built(*, runtime: bool) -> dict[str, object]:
        return {
            "build": {"target": "prism3d", "context": str(ROOT)},
            "environment": {
                "DATABASE_URL": "postgres://prism3d@postgres/prism3d",
                "PRISM3D_MACHINES_DATABASE_URL": "postgres://machines@machines-postgres/machines",
                "PRISM3D_FILAMENT_DATABASE_URL": "postgres://filament@filament-postgres/filament",
                "PRISM3D_PRODUCTION_DATABASE_URL": "postgres://production@production-postgres/production",
            },
            "networks": dict.fromkeys(("database", "machines_database", "filament_database", "production_database")),
            "volumes": [
                mount("prism3d_database", "/var/lib/prism3d/database"),
                *([mount("prism3d_settings", "/var/lib/prism3d/settings")] if runtime else []),
            ],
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
                "storage_database",
                "production_database",
            )
        },
        "volumes": {
            name: {"name": f"{PROJECT}_{name}"}
            for name in (
                "postgres_data",
                "machines_data",
                "filament_data",
                "projects_data",
                "production_data",
                "storage_data",
                "prism3d_database",
                "prism3d_settings",
                "projects_storage",
            )
        },
        "services": {
            "filament-postgres": postgres("filament", "filament_data", "filament_database"),
            "machines-postgres": postgres("machines", "machines_data", "machines_database"),
            "postgres": postgres("prism3d", "postgres_data", "database"),
            "prism3d": built(runtime=True),
            "production-postgres": postgres("production", "production_data", "production_database"),
            "projects": {
                "build": {"target": "projects", "context": str(ROOT)},
                "environment": {
                    "DATABASE_URL": "postgres://projects@projects-postgres/projects",
                    "PRISM3D_STORAGE_DATABASE_URL": "postgres://storage@storage-postgres/storage",
                    "PROJECT_STORAGE_DATA_DIR": "/var/lib/project-storage",
                },
                "networks": {"default": None, "projects_database": None, "storage_database": None},
                "volumes": [mount("projects_storage", "/var/lib/project-storage")],
            },
            "projects-postgres": postgres("projects", "projects_data", "projects_database"),
            "storage-postgres": postgres("storage", "storage_data", "storage_database"),
            "proxy": {"ports": []},
            "workshop-schema": built(runtime=False),
        },
    }


def mount(volume: str, path: str) -> dict[str, object]:
    return {"type": "volume", "source": volume, "target": path, "volume": {}}


def postgres(owner: str, volume: str, network: str) -> dict[str, object]:
    data = mount(volume, "/var/lib/postgresql/data")
    return {
        "environment": {"POSTGRES_USER": owner, "POSTGRES_DB": owner},
        "volumes": [data],
        "networks": {network: None},
    }


class Isolation(unittest.TestCase):
    def test_a_package_confined_to_its_own_project_has_no_problem(self) -> None:
        self.assertEqual(check_isolation(isolated(), PROJECT, POSTGRES_WORKSHOP), [])

    def test_each_way_the_run_could_touch_something_else_is_named(self) -> None:
        valid = isolated()
        cases: list[tuple[Problem, object]] = [
            (Problem(IsolationRule.PROJECT_NAME), changed(valid, "name", to="prism3d")),
            (Problem(IsolationRule.SERVICES), without(valid, "services", "proxy")),
            (
                Problem(IsolationRule.PUBLISHED, "proxy"),
                added(valid, "services", "proxy", "ports", item={"published": "8080"}),
            ),
            (Problem(IsolationRule.PUBLISHED, "proxy"), changed(valid, "services", "proxy", "network_mode", to="host")),
            (Problem(IsolationRule.NETWORK_INTERNAL, "default"), without(valid, "networks", "default", "internal")),
            (
                Problem(IsolationRule.SHARED_RESOURCE, "default"),
                changed(valid, "networks", "default", "external", to=True),
            ),
            (
                Problem(IsolationRule.SHARED_RESOURCE, "postgres_data"),
                changed(valid, "volumes", "postgres_data", "name", to="prism3d_postgres_data"),
            ),
            (
                Problem(IsolationRule.POSTGRES_VOLUME, "postgres"),
                changed(valid, "services", "postgres", "volumes", 0, "type", to="tmpfs"),
            ),
            (
                Problem(IsolationRule.APP_SOURCE, "prism3d"),
                changed(valid, "services", "prism3d", "image", to="prism3d:published"),
            ),
            (
                Problem(IsolationRule.APP_SOURCE, "prism3d"),
                changed(valid, "services", "prism3d", "environment", "DATABASE_URL", to="postgres://db.example.org/x"),
            ),
            (
                Problem(IsolationRule.APP_SOURCE, "workshop-schema"),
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
                self.assertEqual(check_isolation(config, PROJECT, POSTGRES_WORKSHOP), [problem])

    def test_workshop_rejects_an_extra_legacy_filament_service(self) -> None:
        config = changed(isolated(), "services", "filament", to={})
        self.assertEqual(check_isolation(config, PROJECT, POSTGRES_WORKSHOP), [Problem(IsolationRule.SERVICES)])

    def test_filament_needs_its_own_database_role_and_volume(self) -> None:
        valid = isolated()
        cases = [
            (
                IsolationRule.POSTGRES_VOLUME,
                changed(valid, "services", "filament-postgres", "volumes", 0, "source", to="postgres_data"),
            ),
            (
                IsolationRule.POSTGRES_IDENTITY,
                changed(valid, "services", "filament-postgres", "environment", "POSTGRES_USER", to="prism3d"),
            ),
        ]
        for rule, config in cases:
            with self.subTest(rule=rule):
                self.assertEqual(
                    check_isolation(config, PROJECT, POSTGRES_WORKSHOP), [Problem(rule, "filament-postgres")]
                )

    def test_filament_postgres_is_private_to_its_two_consumers(self) -> None:
        valid = isolated()
        for config in (
            without(valid, "services", "workshop-schema", "networks", "filament_database"),
            changed(valid, "services", "proxy", "networks", to={"filament_database": None}),
            changed(valid, "services", "filament-postgres", "networks", "default", to=None),
        ):
            with self.subTest(config=config):
                self.assertEqual(
                    check_isolation(config, PROJECT, POSTGRES_WORKSHOP),
                    [Problem(IsolationRule.OWNER_NETWORK, "filament-postgres")],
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
                self.assertEqual(
                    check_isolation(config, PROJECT, POSTGRES_WORKSHOP), [Problem(IsolationRule.APP_SOURCE, app)]
                )

    def test_production_database_is_not_reachable_from_projects(self) -> None:
        leaked = changed(isolated(), "services", "projects", "networks", "production_database", to=None)
        self.assertEqual(
            check_isolation(leaked, PROJECT, POSTGRES_WORKSHOP),
            [Problem(IsolationRule.OWNER_NETWORK, "production-postgres")],
        )

    def test_standalone_keeps_only_host_and_filament_databases(self) -> None:
        standalone = {
            "name": PROJECT,
            "networks": {
                name: {"name": f"{PROJECT}_{name}", "internal": True}
                for name in ("default", "database", "host_database")
            },
            "volumes": {
                name: {"name": f"{PROJECT}_{name}"} for name in ("postgres_data", "host_data", "filament_database")
            },
            "services": {
                "filament": {
                    "build": {"target": "filament", "context": str(ROOT)},
                    "environment": {
                        "DATABASE_URL": "postgres://prism3d@host-postgres/prism3d",
                        "PRISM3D_FILAMENT_DATABASE_URL": "postgres://filament@postgres/filament",
                    },
                    "networks": {"database": None, "host_database": None},
                    "volumes": [mount("filament_database", "/var/lib/filament/database")],
                },
                "postgres": postgres("filament", "postgres_data", "database"),
                "host-postgres": postgres("prism3d", "host_data", "host_database"),
                "proxy": {},
            },
        }
        self.assertEqual(check_isolation(standalone, PROJECT, POSTGRES_STANDALONE), [])

    def test_anything_already_under_the_project_name_refuses_the_run(self) -> None:
        self.assertEqual(check_unused("", "\n", "", ""), [])
        self.assertEqual(check_unused("", "0123abcd\n", "", ""), [Problem(Rule.REUSED)])


def sqlite_workshop() -> dict[str, object]:
    data = "prism3d_database"
    settings = "prism3d_settings"
    storage = "projects_storage"
    db_mount = mount(data, "/var/lib/prism3d/database")
    build = {"target": "prism3d", "context": str(ROOT)}
    return {
        "name": PROJECT,
        "services": {
            "prism3d": {"build": build, "volumes": [db_mount, mount(settings, "/var/lib/prism3d/settings")]},
            "workshop-schema": {"build": build, "volumes": [db_mount]},
            "projects": {
                "build": {"target": "projects", "context": str(ROOT)},
                "environment": {"PROJECT_STORAGE_DATA_DIR": "/var/lib/project-storage"},
                "volumes": [mount(storage, "/var/lib/project-storage")],
            },
            "proxy": {},
        },
        "networks": {"default": {"name": f"{PROJECT}_default", "internal": True}},
        "volumes": {volume: {"name": f"{PROJECT}_{volume}"} for volume in (data, settings, storage)},
    }


class DefaultIsolation(unittest.TestCase):
    def test_default_uses_persistent_local_files_and_no_postgres_service_or_url(self) -> None:
        self.assertEqual(check_isolation(sqlite_workshop(), PROJECT, WORKSHOP), [])

    def test_default_rejects_an_explicit_url_even_if_blank(self) -> None:
        for value in ("", "postgres://storage@external/storage"):
            candidate = changed(
                sqlite_workshop(), "services", "projects", "environment", "PRISM3D_STORAGE_DATABASE_URL", to=value
            )
            with self.subTest(value=value):
                self.assertEqual(
                    check_isolation(candidate, PROJECT, WORKSHOP), [Problem(IsolationRule.APP_SOURCE, "projects")]
                )

    def test_only_the_workflow_omission_can_clear_an_inherited_production_url(self) -> None:
        config: object = sqlite_workshop()
        for app in ("prism3d", "workshop-schema"):
            config = changed(
                config,
                "services",
                app,
                "environment",
                to={"WORKFLOW_PROFILE": "without_workflow", "PRISM3D_PRODUCTION_DATABASE_URL": ""},
            )
        config = changed(config, "services", "proxy", "environment", to={"WORKFLOW_PROFILE": "without_workflow"})
        self.assertEqual(check_isolation(config, PROJECT, WITHOUT_WORKFLOW), [])
        self.assertEqual(
            check_isolation(config, PROJECT, WORKSHOP),
            [Problem(IsolationRule.APP_SOURCE, app) for app in ("prism3d", "workshop-schema")],
        )

    def test_default_rejects_diverting_sqlite_onto_network_storage(self) -> None:
        candidate = changed(sqlite_workshop(), "volumes", "prism3d_database", "driver_opts", to={"type": "nfs"})
        self.assertEqual(
            check_isolation(candidate, PROJECT, WORKSHOP),
            [Problem(IsolationRule.LOCAL_DISK, app) for app in ("prism3d", "workshop-schema")],
        )

    def test_mixed_workshop_requires_projects_to_use_a_separate_private_storage_database(self) -> None:
        candidate: object = sqlite_workshop()
        candidate = changed(
            candidate, "networks", "storage_database", to={"name": f"{PROJECT}_storage_database", "internal": True}
        )
        candidate = changed(candidate, "volumes", "storage_data", to={"name": f"{PROJECT}_storage_data"})
        candidate = changed(
            candidate, "services", "storage-postgres", to=postgres("storage", "storage_data", "storage_database")
        )
        candidate = changed(
            candidate, "services", "projects", "networks", to={"default": None, "storage_database": None}
        )
        candidate = changed(
            candidate,
            "services",
            "projects",
            "environment",
            "PRISM3D_STORAGE_DATABASE_URL",
            to="postgres://storage@storage-postgres/storage",
        )
        self.assertEqual(check_isolation(candidate, PROJECT, MIXED), [])
        wrong = changed(
            candidate,
            "services",
            "projects",
            "environment",
            "DATABASE_URL",
            to="postgres://storage@storage-postgres/storage",
        )
        self.assertEqual(check_isolation(wrong, PROJECT, MIXED), [Problem(IsolationRule.APP_SOURCE, "projects")])


class SQLiteFiles(unittest.TestCase):
    def test_quiesced_volume_copy_includes_uncheckpointed_migrations(self) -> None:
        with TemporaryDirectory() as tempdir:
            root = Path(tempdir)
            volume = root / "database"
            volume.mkdir()
            database = volume / "filament.sqlite3"
            with closing(sqlite3.connect(database)) as conn:
                conn.execute("PRAGMA journal_mode = WAL")
                conn.execute("CREATE TABLE places (id integer)")
                conn.execute("CREATE TABLE _sqlx_migrations (version integer, success integer, checksum blob)")
                conn.execute("PRAGMA wal_checkpoint(TRUNCATE)")
                conn.execute("INSERT INTO _sqlx_migrations VALUES (1, 1, ?)", (b"\xcd" * 48,))
                conn.commit()
                archive = root / "database.tar"
                with tarfile.open(archive, "w") as files:
                    files.add(volume, arcname="database")
                self.assertEqual(copy_sqlite_files(archive, "database", root), {"filament.sqlite3"})
            schema, history = sqlite_owner(root, MOUNTED)
            self.assertEqual(schema, "_sqlx_migrations\nplaces")
            self.assertEqual(history, f"1|t|{'cd' * 48}")

    def test_missing_file_is_not_silently_created(self) -> None:
        with TemporaryDirectory() as tempdir:
            path = Path(tempdir)
            with self.assertRaises(ToolError):
                sqlite_owner(path, MOUNTED)
            self.assertFalse((path / "filament.sqlite3").exists())


class Library(unittest.TestCase):
    def test_default_local_destination_stays_available(self) -> None:
        library = {
            "id": "library",
            "name": "Workshop Library",
            "kind": "filesystem",
            "is_default": True,
            "available": True,
            "external": None,
        }
        settings = {"can_add_s3": False, "locations": [library]}
        self.assertEqual(default_library(settings), "library")
        self.assertIsNone(default_library(changed(settings, "locations", 0, "available", to=False)))
        self.assertIsNone(default_library(changed(settings, "locations", 0, "available", to=1)))
        self.assertIsNone(default_library(changed(settings, "locations", 0, "is_default", to=False)))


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
        sqlite = "workshop-schema\n"
        reduced = sqlite + "filament-postgres\npostgres\nmachines-postgres\n"
        full = reduced + "production-postgres\n"
        self.assertEqual(check_migration_dependencies(WORKSHOP, sqlite), [])
        self.assertEqual(check_migration_dependencies(WITHOUT_PROJECTS, sqlite), [])
        self.assertEqual(check_migration_dependencies(WITHOUT_WORKFLOW, sqlite), [])
        self.assertEqual(check_migration_dependencies(POSTGRES_WORKSHOP, full), [])
        problem = [Problem(Rule.MIGRATION_DEPENDENCIES)]
        self.assertEqual(check_migration_dependencies(WORKSHOP, sqlite + "prism3d\n"), problem)
        self.assertEqual(check_migration_dependencies(POSTGRES_WORKSHOP, reduced), problem)
        self.assertEqual(check_migration_dependencies(POSTGRES_WORKSHOP, full + "projects-postgres\n"), problem)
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

    def test_a_failed_schema_container_blocks_application_startup(self) -> None:
        with self.assertRaises(ToolError):
            self.start_workshop(exit_status="1")

    def test_an_unmigrated_filament_database_stops_the_app_from_starting(self) -> None:
        with self.assertRaises(ToolError):
            self.start_workshop(unmigrated="filament-postgres")

    def test_an_unmigrated_machines_database_stops_the_app_from_starting(self) -> None:
        with self.assertRaises(ToolError):
            self.start_workshop(unmigrated=MACHINES.service)

    def test_an_unmigrated_production_database_stops_the_app_from_starting(self) -> None:
        with self.assertRaises(ToolError):
            self.start_workshop(unmigrated="production-postgres")

    def start_workshop(self, *, unmigrated: str = "", exit_status: str = "0") -> bool:
        apps_started = False
        checked: set[str] = set()
        stores = {db.service: db.name for db in POSTGRES_WORKSHOP.schema_databases}

        def compose(*args: str, stdin: str | None = None) -> str:
            nonlocal apps_started
            self.assertIsNone(stdin)
            if args == ("ps", "--all", "--quiet", "workshop-schema"):
                return "finished-container"
            if args == ("ps", "--all", "--services"):
                return "\n".join(POSTGRES_WORKSHOP.services if apps_started else {*stores, "workshop-schema"})
            if args[:2] == ("exec", "-T"):
                service = args[2]
                if args[-1].startswith("SELECT version,"):
                    baseline = f"1|t|{'a' * 96}\n"
                    second = stores[service] in {"machines", "filament"}
                    return baseline + (f"2|t|{'b' * 96}\n" if second else "")
                checked.add(service)
                return "" if service == unmigrated else "\n".join(OWNER_TABLES[stores[service]] | {"_sqlx_migrations"})
            if args[0] == "up" and "workshop-schema" not in args:
                self.assertEqual(checked, {HOST.service, MACHINES.service, "filament-postgres", "production-postgres"})
                apps_started = True
            return ""

        with TemporaryDirectory() as tmp:
            project = Run(POSTGRES_WORKSHOP, "unix:///test", Path(tmp))
            with (
                patch.object(project, "do", side_effect=compose),
                patch.object(project, "engine", return_value=exit_status) as engine,
                patch.object(project, "verify_files", return_value={}),
            ):
                try:
                    project.clean_install()
                finally:
                    engine.assert_called_once_with("wait", "finished-container")
        return apps_started


if __name__ == "__main__":
    unittest.main()
