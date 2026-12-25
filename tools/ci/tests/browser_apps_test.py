import unittest
from collections.abc import Mapping, Sequence

from tools.ci.browser_apps import published_uses
from tools.ci.changes import select
from tools.process import ROOT


def browser_apps(paths: Sequence[str], consumers: Mapping[str, set[str]]) -> list[str]:
    return sorted(select(paths, consumers).browser)


class BrowserApps(unittest.TestCase):
    def setUp(self) -> None:
        self.consumers = published_uses(ROOT)

    def test_only_the_owner_runs_for_app_implementation_or_test_changes(self) -> None:
        for owner, path in (
            ("filament", "apps/filament/web/src/spool-resource.ts"),
            ("filament", "apps/filament/service/src/access.rs"),
            ("filament", "e2e/bare-host.filament.browser.ts"),
            ("filament", "e2e/bare-host.filament.config.ts"),
            ("help", "apps/help/web/src/elements/page/page.ts"),
            ("help", "e2e/apps/help/home.browser.ts"),
            ("printers", "apps/printers/service/src/printers/history.rs"),
            ("printers", "apps/printers/web/src/elements/workshop/workshop.ts"),
            ("production", "apps/production/web/src/elements/page/page.ts"),
            ("production", "e2e/bare-host.production.config.ts"),
            ("projects", "apps/projects/service/src/discover/provider.rs"),
            ("projects", "apps/projects/web/src/elements/page/page.ts"),
            ("projects", "e2e/apps/projects/library.browser.ts"),
            ("settings", "apps/settings/web/src/elements/page/page.ts"),
        ):
            with self.subTest(path=path):
                self.assertEqual(browser_apps([path], self.consumers), [owner])

    def test_publication_or_stand_in_changes_include_declared_consumers(self) -> None:
        paths = (
            "apps/filament/web/manifest.json",
            "e2e/contracts/filament.browser.ts",
            "e2e/contracts/stand-ins/filament/web/manifest.json",
        )
        for path in paths:
            with self.subTest(path=path):
                self.assertEqual(browser_apps([path], self.consumers), ["filament", "printers", "settings"])
                self.assertEqual(browser_apps([path], {"filament": {"projects"}}), ["filament", "projects"])
        self.assertEqual(browser_apps(["apps/help/web/manifest.json"], self.consumers), ["help", "settings"])
        self.assertEqual(
            browser_apps(["e2e/contracts/projects-settings.browser.ts"], self.consumers), ["projects", "settings"]
        )

    def test_the_versioned_contract_selects_its_specific_readers(self) -> None:
        self.assertEqual(
            browser_apps(["crates/contracts/src/machines/usage_v1.rs"], self.consumers),
            ["filament", "printers"],
        )
        self.assertEqual(
            browser_apps(["shared/contracts/src/machines/print_records_v1/record.rs"], self.consumers),
            ["printers", "projects"],
        )

    def test_host_shared_and_unclassified_ports_select_all_app_lanes(self) -> None:
        all_apps = ["filament", "help", "printers", "production", "projects", "settings"]
        for path in (
            "host/web/src/main.ts",
            "host/web/release.config.ts",
            "host/web/workshop/entry.ts",
            "shared/web/src/runtime/index.ts",
            "crates/contracts/src/host/identity_v1.rs",
            "crates/contracts/src/future-port.rs",
            "e2e/apps/host.ts",
            "e2e/browser-scratch.ts",
            ".github/workflows/repo.yml",
        ):
            with self.subTest(path=path):
                self.assertEqual(browser_apps([path], self.consumers), all_apps)
        self.assertEqual(browser_apps([], self.consumers), all_apps)

    def test_independent_paths_are_combined_without_duplicates(self) -> None:
        self.assertEqual(
            browser_apps(
                [
                    "e2e/apps/filament/catalog.browser.ts",
                    "apps/projects/web/src/elements/page/page.ts",
                    "apps/projects/web/src/screen/navigation.ts",
                ],
                {},
            ),
            ["filament", "projects"],
        )

    def test_documentation_does_not_run_app_lanes(self) -> None:
        self.assertEqual(browser_apps(["docs/README.md"], {}), [])
