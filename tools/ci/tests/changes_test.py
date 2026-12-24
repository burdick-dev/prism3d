import unittest

from tools.ci.browser_apps import published_uses
from tools.ci.changes import Selection, select
from tools.process import ROOT

APPS = frozenset({"filament", "printers", "production", "projects", "settings"})
SERVICES = frozenset({"filament", "printers", "production", "projects", "host", "shared", "storage"})
WEB = APPS | {"host", "shared"}
POSTGRES = ("postgres",)


class Changes(unittest.TestCase):
    def setUp(self) -> None:
        self.consumers = published_uses(ROOT)

    def test_documentation_skips_owners_but_an_empty_diff_is_conservative(self) -> None:
        self.assertEqual(select([], self.consumers), Selection(SERVICES, WEB, APPS, POSTGRES))
        self.assertEqual(
            select(
                ["README.md", "docs/development/ci.md", "crates/filament-service/migrations/README.md"], self.consumers
            ),
            Selection(),
        )

    def test_implementation_changes_select_only_the_owning_service_or_web_lane_and_browser(self) -> None:
        for app, service in (
            ("filament", "crates/filament-service/src/inventory.rs"),
            ("filament", "apps/filament/service/src/inventory.rs"),
            ("printers", "apps/printers/service/src/printers/store.rs"),
            ("projects", "apps/projects/service/src/library/store.rs"),
            ("production", "apps/production/service/src/lib.rs"),
        ):
            with self.subTest(path=service):
                owner = frozenset({app})
                self.assertEqual(select([service], self.consumers), Selection(service=owner, browser=owner))
        for app in APPS:
            with self.subTest(web=app):
                owner = frozenset({app})
                self.assertEqual(
                    select([f"apps/{app}/web/src/main.ts"], self.consumers), Selection(web=owner, browser=owner)
                )

    def test_browser_tests_do_not_request_unrelated_coverage(self) -> None:
        result = select(["e2e/apps/projects/library.browser.ts"], self.consumers)
        self.assertEqual(result, Selection(browser=frozenset({"projects"})))
        self.assertEqual(result.coverage, [])

    def test_multi_app_changes_select_the_real_composed_check_but_not_every_owner(self) -> None:
        result = select(
            ["apps/printers/service/src/printers/store.rs", "apps/settings/web/src/page.ts"], self.consumers
        )
        self.assertEqual(
            result,
            Selection(frozenset({"printers"}), frozenset({"settings"}), frozenset({"printers", "settings"}), POSTGRES),
        )
        self.assertEqual(result.coverage, ["printers-service", "settings-web"])

    def test_in_process_contract_selects_both_app_readers_and_its_own_contract_tests(self) -> None:
        result = select(["crates/contracts/src/machines/print_records_v1/record.rs"], self.consumers)
        apps = frozenset({"printers", "projects"})
        self.assertEqual(result, Selection(apps | {"shared"}, apps, apps, POSTGRES))
        self.assertEqual(
            result.coverage, ["printers-service", "printers-web", "projects-service", "projects-web", "shared-service"]
        )

    def test_storage_is_independent_and_its_public_contract_adds_consumers(self) -> None:
        self.assertEqual(
            select(["storage/service/migrations/sqlite/0005_local_enrollments.sql"], self.consumers),
            Selection(service=frozenset({"storage"})),
        )
        result = select(["crates/contracts/src/storage/objects_v1/authority.rs"], self.consumers)
        apps = frozenset({"filament", "projects"})
        self.assertEqual(result, Selection(apps | {"storage", "shared"}, apps, apps, POSTGRES))

    def test_publication_consumers_run_web_and_browser_without_a_service_lane(self) -> None:
        apps = frozenset({"filament", "printers", "settings"})
        self.assertEqual(
            select(["apps/filament/web/manifest.json"], self.consumers),
            Selection(web=apps, browser=apps, composed=POSTGRES),
        )

    def test_host_shared_and_workflow_changes_select_every_owner_and_supported_backend(self) -> None:
        for path in (
            "host/service/src/routes.rs",
            "host/web/projects/entry.ts",
            "shared/web/src/runtime/index.ts",
            "crates/prism3d/src/app.rs",
            "crates/contracts/src/host/identity_v1.rs",
            "crates/contracts/src/future-port.rs",
            "shared/http/src/lib.rs",
            "tools/ci/gate.py",
            ".github/workflows/repo.yml",
            ".github/actions/setup-rust-coverage/action.yml",
            "codecov.yml",
        ):
            with self.subTest(path=path):
                self.assertEqual(select([path], self.consumers), Selection(SERVICES, WEB, APPS, POSTGRES))

    def test_shared_dependency_updates_keep_the_unaffected_language_out(self) -> None:
        self.assertEqual(select(["Cargo.lock"], self.consumers), Selection(service=SERVICES, composed=POSTGRES))
        self.assertEqual(select(["bun.lock"], self.consumers), Selection(web=WEB, browser=APPS, composed=POSTGRES))
