import unittest
from unittest.mock import patch

from tools.e2e.components import main


class ComponentRunner(unittest.TestCase):
    def test_rejects_unknown_apps_before_install_or_launch(self) -> None:
        with patch("tools.e2e.components.run") as run:
            self.assertEqual(main(["unpublished"]), 1)
            run.assert_not_called()

    def test_nonzero_browser_status_fails_the_run_and_a_clean_rerun_recovers(self) -> None:
        with (
            patch("tools.e2e.components.run"),
            patch("tools.e2e.components.run_test", side_effect=[2, 0, 0]),
            patch("tools.e2e.components.exit_on_signals"),
            patch("tools.e2e.components.take_turn"),
        ):
            self.assertEqual(main(["projects", "help"]), 1)
            self.assertEqual(main(["help"]), 0)
