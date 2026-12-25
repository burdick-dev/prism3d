import io
import unittest
from contextlib import redirect_stderr
from unittest.mock import patch

from tools.ci.web_lint import main


class WebLint(unittest.TestCase):
    def test_local_owner_does_not_inherit_a_workflow_selection(self) -> None:
        with (
            patch.dict("os.environ", WEB_OWNERS='["host"]', CHECKS='["biome-config"]'),
            patch("tools.ci.web_lint.run") as run,
        ):
            self.assertEqual(main(["printers"]), 0)
            run.assert_called_once_with(
                ["bunx", "--no-install", "biome", "ci", "--error-on-warnings", "apps/printers/web"]
            )

    def test_a_private_printers_change_lints_only_its_web_root(self) -> None:
        self.assert_command('["printers"]', '["source"]', ["apps/printers/web"])

    def test_browser_and_catalog_lint_are_independent_of_application_owners(self) -> None:
        self.assert_command("[]", '["browser-tooling","catalog-script"]', ["e2e", "scripts"])

    def test_a_config_change_checks_every_path_it_governs(self) -> None:
        self.assert_command("[]", '["biome-config"]', ["."])

    def test_no_or_unknown_paths_fail_without_a_workspace_scan(self) -> None:
        for owners in ("[]", '["unknown"]'):
            with (
                self.subTest(owners=owners),
                patch.dict("os.environ", WEB_OWNERS=owners, CHECKS="[]"),
                patch("tools.ci.web_lint.run") as run,
            ):
                self.assertEqual(main([]), 1)
                run.assert_not_called()

    def test_an_unknown_local_owner_is_named_with_the_owners_to_choose_from(self) -> None:
        with patch("tools.ci.web_lint.run") as run, redirect_stderr(io.StringIO()) as stderr:
            self.assertEqual(main(["owner", "printers"]), 1)
            run.assert_not_called()
        self.assertIn(
            "Unknown Biome owners: owner. Choose from filament, help, host, printers, production, projects, "
            "settings, shared",
            stderr.getvalue(),
        )

    def assert_command(self, owners: str, checks: str, paths: list[str]) -> None:
        with patch.dict("os.environ", WEB_OWNERS=owners, CHECKS=checks), patch("tools.ci.web_lint.run") as run:
            self.assertEqual(main([]), 0)
            run.assert_called_once_with(["bunx", "--no-install", "biome", "ci", "--error-on-warnings", *paths])
