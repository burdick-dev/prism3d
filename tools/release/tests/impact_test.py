"""Release impact is about shipped inputs, not the checks a change triggers."""

import unittest

from tools.release import impact


class ImpactTest(unittest.TestCase):
    def assert_impact(self, expected: set[str], *paths: str) -> None:
        for path in paths:
            with self.subTest(path=path):
                self.assertEqual(impact.classify(path, {}), frozenset(expected))

    def test_filament_inventory_and_its_assets_ship_twice(self) -> None:
        self.assert_impact(
            {"workshop", "filament"},
            "apps/filament/service/src/inventory.rs",
            "apps/filament/service/migrations/sqlite/0001_filament.sql",
            "apps/filament/web/src/label-card.css",
            "crates/filament/src/catalog/schema.sql",
            "crates/filament/fonts/OFL.txt",
            "docker/filament-catalog.Dockerfile",
            "host/web/filament/entry.ts",
        )

    def test_workshop_features_do_not_release_a_standalone(self) -> None:
        self.assert_impact(
            {"workshop"},
            "apps/filament/service/src/bundled.rs",
            "apps/printers/service/migrations/postgres/0001_machines.sql",
            "apps/printers/web/src/controls.ts",
            "apps/projects/service/src/library.rs",
            "apps/production/web/manifest.json",
            "apps/production/service/src/store/queue.rs",
            "crates/prism3d/src/production_queue.rs",
            "host/service/src/release/production.rs",
            "host/web/src/workshop-route.ts",
            "host/web/workshop/entry.ts",
            "host/web/projects/entry.ts",
            "scripts/filaments.ts",
        )

    def test_shared_services_and_build_inputs_affect_both_products_not_the_database_chart(self) -> None:
        self.assert_impact(
            {"workshop", "filament"},
            "host/service/src/identity.rs",
            "host/web/src/sign-in/mount.ts",
            "apps/settings/web/src/sections/people/people.ts",
            "apps/help/web/src/elements/page/page.ts",
            "crates/home-assistant/src/observations.rs",
            "observations/service/Cargo.toml",
            "storage/service/migrations/postgres/0001_local_locations.sql",
            "shared/http/src/lib.rs",
            "shared/snapshots/src/lib.rs",
            "shared/web/foundation-tokens.css",
            "Cargo.lock",
            "bun.lock",
            "Dockerfile",
            "tools/release/products.py",
            "tools/release/package_alpha.py",
        )

    def test_no_product_links_the_observations_library_yet(self) -> None:
        self.assert_impact(
            set(),
            "observations/service/src/lib.rs",
            "observations/service/tests/history.rs",
            "observations/service/migrations/postgres/0001_history.sql",
            "observations/service/migrations/sqlite/0001_history.sql",
        )

    def test_bundled_help_and_its_images_follow_the_owning_app(self) -> None:
        self.assert_impact(
            {"workshop", "filament"},
            "apps/filament/help/places.md",
            "apps/filament/help/library-label.png",
            "apps/help/help/workshop.md",
            "apps/settings/help/sign-in.md",
        )
        self.assert_impact({"workshop"}, "apps/projects/help/revision-map.png", "apps/printers/help/fleet.md")

    def test_a_publication_reaches_its_readers_but_private_changes_do_not(self) -> None:
        consumers = {"printers": {"settings"}}
        manifest = "apps/printers/web/manifest.json"
        self.assertEqual(impact.classify(manifest, {}), {"workshop"})
        self.assertEqual(impact.classify(manifest, consumers), {"workshop", "filament"})
        self.assertEqual(impact.classify("apps/printers/web/src/controls.ts", consumers), {"workshop"})

    def test_machine_contracts_differ_by_reader(self) -> None:
        self.assert_impact(
            {"workshop", "filament"},
            "crates/contracts/src/machines/materials_v1/current.rs",
            "crates/contracts/src/machines/usage_v1.rs",
            "crates/contracts/src/observations/measurements_v1.rs",
            "crates/contracts/src/host/identity_v1.rs",
        )
        self.assert_impact(
            {"workshop"},
            "crates/contracts/src/machines/print_records_v1/record.rs",
            "crates/contracts/src/machines/dispatch_v1.rs",
            "crates/contracts/src/production/dispatch_v1.rs",
            "crates/contracts/src/host/production_access_v1.rs",
        )

    def test_standalone_and_workshop_packages_are_independent(self) -> None:
        self.assert_impact(
            {"filament"},
            "compose.filament.yaml",
            "deploy/compose/filament.postgres.yaml",
            "deploy/compose/filament.settings.yaml",
            "deploy/charts/filament/templates/proxy.yaml",
            "apps/filament/service/src/main.rs",
        )
        self.assert_impact(
            {"workshop"},
            "compose.yaml",
            "deploy/compose/managed-clips.yaml",
            "deploy/compose/postgres.yaml",
            "deploy/charts/prism3d/templates/clip-storage.yaml",
            "deploy/charts/prism3d/Caddyfile",
            "deploy/container/entrypoint.sh",
        )

    def test_the_optional_database_chart_also_affects_both_products(self) -> None:
        self.assert_impact({"workshop", "filament", "postgres"}, "deploy/charts/postgres/templates/database.yaml")

    def test_docs_site_and_checks_do_not_ship(self) -> None:
        self.assert_impact(
            set(),
            "docs/adr/0032-product-releases.md",
            "deploy/alpha/filament-standalone.md",
            "site/src/docs.ts",
            "apps/filament/service/api/v1.yaml",
            "apps/filament/service/migrations/README.md",
            "tools/ci/browser_apps.py",
            ".github/workflows/site.yml",
            ".coderabbit.yaml",
            "REVIEW.md",
        )

    def test_test_inputs_stay_out_even_when_they_exercise_a_public_contract(self) -> None:
        self.assert_impact(
            set(),
            "e2e/contracts/printers.browser.ts",
            "crates/contracts/tests/production_access_v1.rs",
            "crates/test-support/src/host.rs",
            "crates/observations-bench/src/archive.rs",
            "apps/filament/service/tests/inventory.rs",
            "apps/printers/service/src/printers/positions_tests/changes.rs",
            "apps/projects/service/src/test_database.rs",
            "crates/identity/src/sign_in/provider_tests.rs",
            "host/service/src/config/tests.rs",
            "host/service/examples/projects_host.rs",
            "host/web/release-document.test.ts",
            "shared/web/__tests__/setup.ts",
        )

    def test_unknown_inputs_and_consumers_require_review(self) -> None:
        for path in (
            "new-build-input",
            ".new-policy.yaml",
            "deploy/charts/new/Chart.yaml",
            "deploy/compose/new.yaml",
            "apps/new/help/page.md",
            "apps/filament/new/entry.ts",
            "crates/contracts/src/machines/unknown.rs",
            "crates/contracts/src/host/new_v1.rs",
            "crates/contracts/src/new_v1.rs",
            "shared/new/src/lib.rs",
        ):
            with self.subTest(path=path):
                self.assertIsNone(impact.classify(path, {}))
        self.assertIsNone(impact.classify("apps/printers/web/manifest.json", {"printers": {"unknown"}}))
