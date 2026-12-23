import unittest

from tools.packaging.checks import Problem
from tools.packaging.recovery import (
    STANDALONE,
    WORKSHOP,
    Images,
    Rule,
    check_denied,
    check_empty,
    check_filament_dependencies,
    check_inventory,
    check_isolation,
    check_refusal,
    check_schema,
    check_unused,
    images,
    labels,
)
from tools.packaging.tests.mutate import added, changed, without

PROJECT = "prism3d-check-workshop-0123"


def isolated() -> dict[str, object]:
    def built() -> dict[str, object]:
        return {"build": {"target": "x"}, "environment": {"DATABASE_URL": "postgres://prism3d@postgres/prism3d"}}

    data = {"type": "volume", "source": "postgres_data", "target": "/var/lib/postgresql/data", "volume": {}}
    return {
        "name": PROJECT,
        "networks": {"default": {"name": f"{PROJECT}_default", "internal": True}},
        "volumes": {"postgres_data": {"name": f"{PROJECT}_postgres_data"}},
        "services": {
            "filament": built(),
            "postgres": {"volumes": [data]},
            "prism3d": built(),
            "proxy": {"ports": []},
            "workshop-schema": built(),
        },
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
            (Problem(Rule.PUBLISHED, "filament"), changed(valid, "services", "filament", "network_mode", to="host")),
            (Problem(Rule.NETWORK_INTERNAL), without(valid, "networks", "default", "internal")),
            (Problem(Rule.SHARED_RESOURCE, "default"), changed(valid, "networks", "default", "external", to=True)),
            (
                Problem(Rule.SHARED_RESOURCE, "postgres_data"),
                changed(valid, "volumes", "postgres_data", "name", to="prism3d_postgres_data"),
            ),
            (Problem(Rule.POSTGRES_VOLUME), changed(valid, "services", "postgres", "volumes", 0, "type", to="tmpfs")),
            (
                Problem(Rule.APP_SOURCE, "prism3d"),
                changed(valid, "services", "prism3d", "image", to="prism3d:published"),
            ),
            (
                Problem(Rule.APP_SOURCE, "filament"),
                changed(valid, "services", "filament", "environment", "DATABASE_URL", to="postgres://db.example.org/x"),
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

    def test_standalone_filament_has_no_printer_service(self) -> None:
        standalone = without(without(isolated(), "services", "prism3d"), "services", "workshop-schema")
        standalone = changed(
            standalone,
            "services",
            "filament",
            "environment",
            "DATABASE_URL",
            to="postgres://filament@postgres/filament",
        )
        self.assertEqual(check_isolation(standalone, PROJECT, STANDALONE), [])

    def test_anything_already_under_the_project_name_refuses_the_run(self) -> None:
        self.assertEqual(check_unused("", "\n", "", ""), [])
        self.assertEqual(check_unused("", "0123abcd\n", "", ""), [Problem(Rule.REUSED)])


class Arguments(unittest.TestCase):
    def test_no_arguments_builds_the_images(self) -> None:
        self.assertIsNone(images([]))

    def test_two_local_images_are_reused(self) -> None:
        self.assertEqual(
            images(["--images", "prism3d:alpha", "filament:alpha"]), Images("prism3d:alpha", "filament:alpha")
        )

    def test_any_other_arguments_are_a_usage_error(self) -> None:
        for argv in (["--images", "prism3d:alpha"], ["prism3d:alpha", "filament:alpha"], ["--images", "a", "b", "c"]):
            with self.subTest(argv=argv), self.assertRaises(ValueError):
                images(argv)


def stock(place: str = "A1B", spool: str = "S1234", grams: int = 417) -> dict[str, object]:
    spools = [{"code": spool, "starting_grams": grams, "remaining_grams": 417}]
    return {"places": [{"name": "Recovery shelf", "code": place, "spools": spools}], "not_placed": []}


class Verification(unittest.TestCase):
    def test_bundled_filament_does_not_start_the_workshop_server(self) -> None:
        services = "filament\npostgres\nworkshop-schema\n"
        self.assertEqual(check_filament_dependencies(services), [])
        problem = [Problem(Rule.FILAMENT_DEPENDENCIES)]
        self.assertEqual(check_filament_dependencies(services + "prism3d\n"), problem)
        self.assertEqual(check_filament_dependencies("filament\npostgres\n"), problem)

    def test_each_package_has_only_its_own_tables(self) -> None:
        self.assertEqual(check_schema(WORKSHOP, "t|t|f\n"), [])
        self.assertEqual(check_schema(STANDALONE, "f|f|t\n"), [])

    def test_the_other_packages_schema_is_reported(self) -> None:
        self.assertEqual(check_schema(WORKSHOP, "f|f|t\n"), [Problem(Rule.SCHEMA)])
        self.assertEqual(check_schema(STANDALONE, "t|t|t\n"), [Problem(Rule.SCHEMA)])

    def test_only_a_forbidden_answer_shows_the_write_was_denied(self) -> None:
        self.assertEqual(check_denied("403"), [])
        self.assertEqual(check_denied("201"), [Problem(Rule.WRITE_ALLOWED, "HTTP 201")])
        self.assertEqual(check_denied("502"), [Problem(Rule.WRITE_ALLOWED, "HTTP 502")])

    def test_a_clean_install_has_an_empty_inventory(self) -> None:
        self.assertEqual(check_empty({"places": [], "not_placed": []}), [])
        self.assertEqual(check_empty(stock()), [Problem(Rule.INVENTORY_NOT_EMPTY)])

    def test_the_migrated_shelf_and_spool_carry_their_label_codes(self) -> None:
        self.assertEqual(labels(stock()), ("A1B", "S1234"))

    def test_a_missing_backfill_or_label_is_not_the_migrated_inventory(self) -> None:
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
                    check_refusal(status, said, "bundled", reason), [Problem(Rule.MODE_ACCEPTED, "bundled")]
                )


if __name__ == "__main__":
    unittest.main()
