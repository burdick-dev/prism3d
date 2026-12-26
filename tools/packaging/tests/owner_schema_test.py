import unittest

from tools.packaging.checks import Problem
from tools.packaging.owner_schema import HISTORY, OWNER_TABLES, Rule, check_history, check_schema


class Schema(unittest.TestCase):
    def test_each_owner_keeps_its_own_tables_and_standard_history_name(self) -> None:
        for owner, tables in OWNER_TABLES.items():
            with self.subTest(owner=owner):
                self.assertEqual(check_schema(owner, "\n".join(tables | {HISTORY})), [])

    def test_a_missing_table_or_another_owners_table_is_an_error_even_without_old_history(self) -> None:
        self.assertEqual(
            check_schema("filament", "_sqlx_migrations\nplaces\nspools\nprofiles\n"),
            [
                Problem(
                    Rule.SCHEMA, "filament: missing ['drying_entries', 'drying_entry_spools'], unexpected ['profiles']"
                )
            ],
        )

    def test_obsolete_production_tables_and_the_dispatch_column_are_rejected(self) -> None:
        extra = {"production_submissions", "jobs.dispatch_review_id"}
        actual = "\n".join(OWNER_TABLES["machines"] | {HISTORY} | extra)
        self.assertEqual(
            check_schema("machines", actual),
            [Problem(Rule.SCHEMA, f"machines: missing [], unexpected {sorted(extra)}")],
        )

    def test_one_successful_baseline(self) -> None:
        checksum = "a" * 96
        self.assertEqual(check_history("production", f"1|t|{checksum}\n"), [])
        for actual in ("", f"1|f|{checksum}\n", f"1|t|{checksum}\n2|t|{checksum}\n", f"2|t|{checksum}\n"):
            with self.subTest(actual=actual):
                self.assertEqual(check_history("production", actual), [Problem(Rule.HISTORY, "production")])

    def test_machines_requires_the_clip_tiering_migration(self) -> None:
        checksum = "a" * 96
        old = f"1|t|{checksum}\n2|t|{checksum}\n3|t|{checksum}\n4|t|{checksum}\n"
        self.assertEqual(check_history("machines", old), [Problem(Rule.HISTORY, "machines")])
        self.assertEqual(check_history("machines", old + f"5|t|{checksum}\n"), [])

    def test_host_requires_the_snapshot_journal(self) -> None:
        checksum = "a" * 96
        old = f"1|t|{checksum}\n2|t|{checksum}\n"
        self.assertEqual(check_history("prism3d", old), [Problem(Rule.HISTORY, "prism3d")])
        self.assertEqual(check_history("prism3d", old + f"3|t|{checksum}\n"), [])

    def test_filament_and_projects_require_all_migrations_in_order(self) -> None:
        checksum = "a" * 96
        baseline = f"1|t|{checksum}\n"
        applied = f"2|t|{checksum}\n"
        for owner in ("filament", "projects"):
            history = baseline + applied
            if owner == "projects":
                self.assertEqual(check_history(owner, history), [Problem(Rule.HISTORY, owner)])
                history += f"3|t|{checksum}\n"
            self.assertEqual(check_history(owner, history), [])
            for actual in (baseline, applied, applied + baseline, baseline + f"2|f|{checksum}\n"):
                with self.subTest(owner=owner, actual=actual):
                    self.assertEqual(check_history(owner, actual), [Problem(Rule.HISTORY, owner)])

    def test_storage_requires_its_own_complete_history(self) -> None:
        checksum = "a" * 96
        versions = [f"{version}|t|{checksum}\n" for version in range(1, 15)]
        self.assertEqual(check_history("storage", "".join(versions)), [])
        self.assertEqual(check_history("storage", "".join(versions[:-1])), [Problem(Rule.HISTORY, "storage")])
        self.assertEqual(
            check_schema("storage", "_sqlx_migrations\nprojects\nstorage_locations\n"),
            [
                Problem(
                    Rule.SCHEMA,
                    "storage: missing ['storage_installation', 'storage_local_enrollments', "
                    "'storage_policies', 'storage_policy_assignments', 'storage_snapshot_pins', "
                    "'storage_snapshot_sets', 'storage_transfers', 'storage_writes'], "
                    "unexpected ['projects']",
                )
            ],
        )
