import unittest
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.ci.migration_numbers import Duplicate, NoHistoriesError, Unnumbered, check_repository


class MigrationNumbers(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def add(self, service: str, filename: str) -> Path:
        path = self.root / service / "migrations" / filename
        path.parent.mkdir(parents=True, exist_ok=True)
        path.touch()
        return path

    def test_a_directory_with_no_histories_cannot_pass_without_checking_anything(self) -> None:
        with self.assertRaises(NoHistoriesError):
            check_repository(self.root)

    def test_independent_services_can_reuse_numbers(self) -> None:
        for service in ("crates/prism3d", "crates/filament-service", "apps/projects/service"):
            self.add(service, "0001_initial.sql")
        self.add("crates/filament-service", "standalone/0000_baseline.sql")
        self.add("apps/projects/service", "README.md")
        self.assertEqual(check_repository(self.root), [])

    def test_sql_without_a_number_is_not_silently_ignored(self) -> None:
        unnumbered = self.add("apps/projects/service", "missing_number.sql")
        self.assertEqual(check_repository(self.root), [Unnumbered(unnumbered)])

    def test_every_conflicting_path_is_reported_and_renumbering_clears_it(self) -> None:
        shipped = self.add("crates/prism3d", "0043_accounts.sql")
        new = self.add("crates/prism3d", "43_controls.sql")
        standalone = self.add("crates/filament-service", "standalone/0033_local_identity.sql")
        shared = self.add("crates/filament-service", "0033_inventory.sql")
        self.assertEqual(
            check_repository(self.root),
            [Duplicate(33, (shared, standalone)), Duplicate(43, (shipped, new))],
        )

        new.rename(new.with_name("0044_controls.sql"))
        shared.rename(shared.with_name("0034_inventory.sql"))
        self.assertEqual(check_repository(self.root), [])
