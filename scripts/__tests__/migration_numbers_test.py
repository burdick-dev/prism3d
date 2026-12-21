import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory


CHECK = Path(__file__).resolve().parents[1] / "check_migration_numbers.py"


class MigrationNumbers(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def add(self, service, filename):
        path = self.root / "crates" / service / "migrations" / filename
        path.parent.mkdir(parents=True, exist_ok=True)
        path.touch()
        return path

    def check(self):
        return subprocess.run([sys.executable, CHECK], cwd=self.root, capture_output=True, text=True)

    def test_wrong_working_directory_cannot_pass_without_checking_anything(self):
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("repository root", result.stderr)

    def test_independent_services_can_reuse_numbers(self):
        for service in ("prism3d", "filament-service", "project-service"):
            self.add(service, "0001_initial.sql")
        self.add("filament-service", "standalone/0000_baseline.sql")
        self.add("project-service", "README.md")
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_sql_without_a_number_is_not_silently_ignored(self):
        self.add("project-service", "missing_number.sql")
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("missing_number.sql", result.stderr)

    def test_reports_all_conflicting_paths_and_passes_after_renumbering(self):
        shipped = self.add("prism3d", "0043_accounts.sql")
        new = self.add("prism3d", "43_controls.sql")
        standalone = self.add("filament-service", "standalone/0033_local_identity.sql")
        shared = self.add("filament-service", "0033_inventory.sql")
        result = self.check()
        self.assertNotEqual(result.returncode, 0)
        for path in (shipped, new, standalone, shared):
            self.assertIn(str(path.relative_to(self.root)), result.stderr)

        new.rename(new.with_name("0044_controls.sql"))
        shared.rename(shared.with_name("0034_inventory.sql"))
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stderr)
