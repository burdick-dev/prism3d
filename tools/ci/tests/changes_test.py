import unittest
from dataclasses import replace

from tools.ci.browser_apps import published_uses
from tools.ci.changes import APPS, FULL, SERVICES, WEB, Selection, select
from tools.ci.check_inputs import CHECKS, INPUTS
from tools.process import ROOT

ENGINES = ("sqlite", "postgres")
WORKSHOP = ["composed-sqlite", "composed-postgres", "screenshots"]


class Changes(unittest.TestCase):
    def setUp(self) -> None:
        self.consumers = published_uses(ROOT)

    def plan(self, *paths: str) -> Selection:
        return select(paths, self.consumers)

    def test_docs_run_only_their_own_check_but_an_empty_diff_or_unknown_input_is_conservative(self) -> None:
        docs = self.plan(
            "README.md", "deploy/alpha/filament-standalone.md", "apps/filament/service/migrations/README.md"
        )
        self.assertEqual(docs, Selection(checks=frozenset({"docs"})))
        self.assertEqual(docs.tool_jobs, frozenset())
        self.assertEqual(self.plan("LICENSE", ".github/CODEOWNERS", ".coderabbit.yaml"), Selection())
        self.assertEqual(self.plan(".coderabbit.yaml", "REVIEW.md"), docs)
        self.assertEqual(self.plan("apps/new-app/web/index.ts"), replace(FULL, visual=True))
        for paths in (
            (),
            ("new-build-input.toml",),
            (".new-policy.yaml",),
            ("crates/contracts/src/future-port.rs",),
            ("deploy/compose/future.yaml",),
        ):
            with self.subTest(paths=paths):
                self.assertEqual(self.plan(*paths), FULL)

    def test_private_printers_source_selects_real_composition_and_peer_evidence_not_peer_owners(self) -> None:
        result = self.plan("apps/printers/service/src/printers/history.rs")
        self.assertEqual(result.service, {"printers"})
        self.assertEqual(result.rust_lint, {"printers", "prism3d"})
        self.assertEqual(result.rust_lanes, {"printers", "prism3d", "filament-machines"})
        self.assertEqual(result.coverage, ["printers-service"])
        self.assertEqual(result.web, set())
        self.assertEqual(result.browser, {"printers"})
        self.assertEqual(result.composed, ENGINES)
        self.assertEqual(result.sandboxes, [*WORKSHOP, "printers-sqlite", "printers-postgres"])
        self.assertEqual(result.checks, {"source", "queries"})
        self.assertEqual(result.tool_jobs, {"scripts", "lint"})

    def test_real_owner_inputs_select_both_engines_without_unrelated_suites(self) -> None:
        pair = ["printers-sqlite", "printers-postgres"]
        for path in (
            "e2e/printers-owner.browser.ts",
            "e2e/printers-controls.owner.browser.ts",
            "e2e/printers-postgres.yaml",
            "deploy/compose/managed-clips.yaml",
            "e2e/workshop-without-filament.compose.yaml",
        ):
            with self.subTest(path=path):
                plan = self.plan(path)
                self.assertEqual(plan.sandboxes, pair)
                self.assertEqual(plan.browser, set())
                self.assertEqual(plan.coverage, [])
        for path in (
            "apps/printers/web/src/main.ts",
            "e2e/server/server.ts",
        ):
            with self.subTest(path=path):
                self.assertEqual(self.plan(path).sandboxes, [*WORKSHOP, *pair])
        for path in (
            "apps/help/web/src/elements/page/page.ts",
            "apps/settings/web/src/main.ts",
            "apps/production/service/src/main.rs",
            "e2e/composed.browser.ts",
            "e2e/composed-sandbox.ts",
        ):
            with self.subTest(path=path):
                self.assertEqual(self.plan(path).sandboxes, WORKSHOP)
        for path in ("e2e/owner-database.ts", "e2e/owner-passkey.ts"):
            self.assertEqual(self.plan(path).sandboxes, FULL.sandboxes)
        self.assertEqual(self.plan("e2e/apps/printers/fleet.browser.ts", "tools/ci/rust_owners.py").sandboxes, [])

    def test_each_owner_has_its_own_engine_pair_and_only_runtime_changes_add_the_workshop(self) -> None:
        for app in ("projects", "filament", "printers"):
            pair = [f"{app}-sqlite", f"{app}-postgres"]
            for path in (f"apps/{app}/web/src/main.ts", f"apps/{app}/service/src/lib.rs"):
                with self.subTest(path=path):
                    plan = self.plan(path)
                    self.assertEqual(plan.browser, {app})
                    self.assertEqual(plan.sandboxes, [*WORKSHOP, *pair])
            plan = self.plan(f"e2e/{app}-downloads.owner.browser.ts")
            self.assertEqual(plan.sandboxes, pair)
            self.assertFalse(plan.browser | plan.web | plan.service)

    def test_sandbox_dependencies_follow_the_services_actually_installed(self) -> None:
        all_owners = {"filament", "projects", "printers"}
        for path, owners in (
            ("compose.filament.yaml", {"filament"}),
            ("deploy/compose/filament.postgres.yaml", {"filament"}),
            ("e2e/standalone.yaml", {"filament"}),
            ("e2e/invoice-files.ts", {"filament"}),
            ("e2e/projects-postgres.yaml", {"projects"}),
            ("e2e/projects-standalone.Caddyfile", {"projects"}),
            ("e2e/projects-owner-files.ts", {"projects"}),
            ("crates/test-support/src/lib.rs", {"projects"}),
            ("e2e/fixtures/inbox/hook.3mf", {"projects"}),
            ("e2e/owner-session.ts", all_owners),
            ("e2e/owner-database.ts", all_owners),
            ("host/service/src/lib.rs", all_owners),
            ("shared/http/src/lib.rs", all_owners),
            ("shared/snapshots/src/lib.rs", all_owners),
            ("tools/e2e/sandbox.py", all_owners),
            ("Dockerfile", all_owners),
            ("deploy/compose/postgres.yaml", {"printers", "projects"}),
            ("crates/contracts/src/machines/units_v1.rs", {"filament", "printers"}),
            ("storage/service/src/lib.rs", {"filament", "projects"}),
        ):
            with self.subTest(path=path):
                self.assertEqual(self.plan(path).standalone, owners)

    def test_service_test_edits_do_not_select_peer_or_browser_work(self) -> None:
        for owner, path in (
            ("filament", "apps/filament/service/tests/inventory/main.rs"),
            ("printers", "apps/printers/service/src/printers/history_tests.rs"),
            ("projects", "apps/projects/service/tests/library.rs"),
            ("production", "apps/production/service/tests/store.rs"),
            ("storage", "storage/service/tests/registry.rs"),
        ):
            with self.subTest(path=path):
                result = self.plan(path)
                self.assertEqual(result.rust_lanes, {owner})
                self.assertEqual(result.service, {owner})
                self.assertEqual(result.coverage, [f"{owner}-service"])
                self.assertEqual(result.browser, set())
                self.assertEqual(result.composed, ())

    def test_private_web_changes_select_only_the_owning_app_and_its_coverage(self) -> None:
        for app in APPS:
            with self.subTest(app=app):
                result = self.plan(f"apps/{app}/web/src/main.ts")
                self.assertEqual(result.rust_lanes, set())
                self.assertEqual(result.web, {app})
                self.assertEqual(result.browser, {app})
                self.assertEqual(result.composed, ENGINES)
                self.assertEqual(result.coverage, [f"{app}-web"])

    def test_browser_cases_do_not_request_application_coverage(self) -> None:
        result = self.plan("e2e/apps/projects/library.browser.ts")
        self.assertEqual(result.browser, {"projects"})
        self.assertEqual(result.checks, {"browser-tooling", "source"})
        self.assertEqual(result.coverage, [])

    def test_production_keeps_the_projects_peer_and_a_selected_owner_does_not_run_it_twice(self) -> None:
        production = "apps/production/service/migrations/sqlite/0001_production.sql"
        result = self.plan(production)
        self.assertEqual(result.service, {"production"})
        self.assertEqual(result.rust_lanes, {"prism3d", "production", "projects-production"})
        self.assertEqual(result.coverage, ["production-service"])
        self.assertEqual(result.checks, {"migrations"})
        both = self.plan(production, "apps/projects/service/tests/library.rs")
        self.assertEqual(both.rust_lanes, {"prism3d", "production", "projects"})

    def test_rust_bundle_keeps_host_coverage_separate_from_printers(self) -> None:
        result = self.plan("crates/prism3d/src/app.rs")
        self.assertEqual(result.rust_lanes, {"host", "prism3d"})
        self.assertEqual(result.coverage, ["host-service"])
        self.assertEqual(result.browser, set())
        self.assertEqual(result.composed, ENGINES)
        self.assertEqual(self.plan("crates/filament/src/import/mod.rs").service, {"filament", "host"})

    def test_in_process_contract_selects_declared_readers_and_shared_contract_tests(self) -> None:
        result = self.plan("crates/contracts/src/machines/print_records_v1/record.rs")
        self.assertEqual(result.service, {"printers", "projects", "shared"})
        self.assertEqual(result.rust_lanes, {"printers", "projects", "shared", "prism3d"})
        self.assertEqual(result.browser, {"printers", "projects"})
        self.assertEqual(result.web, {"printers", "projects"})
        self.assertEqual(result.composed, ENGINES)

    def test_storage_runtime_inputs_keep_both_linked_app_consumers(self) -> None:
        storage = self.plan("storage/service/migrations/sqlite/0005_local_enrollments.sql")
        self.assertEqual(storage.service, {"storage", "filament", "projects"})
        self.assertEqual(storage.rust_lanes, {"storage", "filament", "projects", "prism3d"})
        self.assertEqual(storage.checks, {"migrations"})

    def test_unlinked_observations_selects_only_shared_rust_and_its_validators(self) -> None:
        for path, checks in (
            ("src/store/mod.rs", {"source", "queries"}),
            ("tests/history.rs", {"source"}),
            ("migrations/postgres/0001_history.sql", {"migrations"}),
            ("migrations/sqlite/0001_history.sql", {"migrations"}),
        ):
            with self.subTest(path=path):
                result = self.plan(f"observations/service/{path}")
                self.assertEqual(result, Selection(service=frozenset({"shared"}), checks=frozenset(checks)))
                self.assertEqual(result.coverage, ["shared-service"])

    def test_published_manifest_follows_actual_uses_and_does_not_select_rust(self) -> None:
        result = self.plan("apps/filament/web/manifest.json")
        self.assertEqual(result.web, {"filament", "printers", "settings"})
        self.assertEqual(result.browser, result.web)
        self.assertEqual(result.composed, ENGINES)
        self.assertEqual(result.service, set())

    def test_shared_and_workspace_inputs_select_their_language_consumers(self) -> None:
        for path in ("Cargo.lock", "crates/test-support/build.rs", "shared/snapshots/src/store.rs"):
            with self.subTest(path=path):
                result = self.plan(path)
                self.assertEqual(result.service, SERVICES)
                self.assertEqual(result.web, set())
                self.assertEqual(result.composed, ENGINES)
        for path in ("shared/http/src/lib.rs", "shared/home-assistant/src/client.rs"):
            with self.subTest(path=path):
                result = self.plan(path)
                self.assertEqual(result.service, {"shared", "host", "printers", "filament"})
                self.assertEqual(result.web, set())
                self.assertEqual(result.composed, ENGINES)
        for path in ("bun.lock", "shared/web/src/runtime/index.ts", "host/web/projects/entry.ts"):
            with self.subTest(path=path):
                result = self.plan(path)
                self.assertEqual(result.service, set())
                self.assertEqual(result.web, WEB)
                self.assertEqual(result.browser, APPS)

    def test_coverage_tools_only_select_the_producers_they_exercise(self) -> None:
        for path, service, web in (
            ("tools/ci/rust_owners.py", SERVICES, set()),
            ("tools/ci/rust_postgres.py", SERVICES, set()),
            ("tools/ci/rust_fixtures.py", SERVICES, set()),
            ("tools/ci/web_owners.py", set(), WEB),
            ("tools/ci/lit_build.py", set(), WEB),
            ("tools/ci/coverage/web_lcov.py", set(), WEB),
            ("tools/ci/coverage/reports.py", SERVICES, WEB),
            ("tools/ci/coverage/owner_lcov.py", SERVICES, WEB),
            ("codecov.yml", SERVICES, WEB),
            (".github/workflows/main-coverage.yml", SERVICES, WEB),
            (".github/actions/publish-coverage/action.yml", SERVICES, WEB),
        ):
            with self.subTest(path=path):
                checks = {"python", "workflows"} if path.startswith(".github/") else {"python"}
                self.assertEqual(
                    self.plan(path),
                    Selection(service=frozenset(service), web=frozenset(web), checks=frozenset(checks)),
                )

    def test_tooling_tests_do_not_inherit_the_jobs_of_the_code_they_test(self) -> None:
        for path in (
            "tools/ci/coverage/tests/reports_test.py",
            "tools/ci/tests/rust_owners_test.py",
            "tools/e2e/tests/sandbox_test.py",
            "tools/packaging/tests/filament_test.py",
        ):
            with self.subTest(path=path):
                self.assertEqual(self.plan(path), Selection(checks=frozenset({"python"})))
        self.assertEqual(
            self.plan("tools/e2e/sandbox.py"),
            Selection(
                composed=ENGINES,
                checks=frozenset({"python"}),
                standalone=frozenset({"printers", "filament", "projects"}),
            ),
        )

    def test_runner_changes_do_not_hide_independent_application_checks(self) -> None:
        plan = self.plan("tools/ci/rust_owners.py", "apps/printers/web/src/index.ts")
        self.assertEqual(plan.rust_lanes, SERVICES | {"prism3d"})
        self.assertEqual(plan.web, {"printers"})
        self.assertEqual(plan.browser, {"printers"})
        self.assertEqual(plan.composed, ENGINES)
        self.assertEqual(plan.checks, {"python", "source"})

    def test_the_figma_export_its_generator_and_each_generated_file_select_the_tokens_check(self) -> None:
        tokens = Selection(checks=frozenset({"docs", "tokens"}))
        self.assertEqual(self.plan("docs/design/tokens.md", "docs/design/README.md"), tokens)
        self.assertEqual(self.plan("tools/design/tokens.py"), Selection(checks=frozenset({"python", "tokens"})))
        for path in ("figma-tokens.json", "foundation-tokens.css", "appearance-canvas.css"):
            with self.subTest(path=path):
                plan = self.plan(f"shared/web/{path}")
                self.assertIn("tokens", plan.checks)
                self.assertEqual((plan.web, plan.tool_jobs >= {"scripts"}), (WEB, True))

    def test_component_spec_and_budget_run_the_isolated_owners_not_a_visual_render(self) -> None:
        for path in ("shared/web/figma-components.json", "e2e/apps/figma/ratchet.txt"):
            plan = self.plan(path)
            self.assertEqual(plan.browser, {"filament", "help", "printers", "projects", "settings"})
            self.assertIn("components", plan.checks)
            self.assertFalse(plan.visual)
            self.assertEqual(plan.web, set())
        self.assertEqual(self.plan("e2e/apps/help/figma.browser.ts").browser, {"help"})
        self.assertEqual(self.plan("apps/production/web/manifest.json").browser, {"production", "printers"})

    def test_help_pages_and_images_check_links_and_build_only_their_own_publications(self) -> None:
        for app in APPS:
            for file in ("places.md", "inventory/images/shelf.png"):
                with self.subTest(app=app, file=file):
                    self.assertEqual(
                        self.plan(f"apps/{app}/help/{file}", "docs/README.md"),
                        Selection(web=frozenset({app}), checks=frozenset({"docs", "help", "site"})),
                    )
        self.assertEqual(
            self.plan("apps/filament/help/places.md", "apps/help/help/workshop.md"),
            Selection(web=frozenset({"filament", "help"}), checks=frozenset({"docs", "help", "site"})),
        )

    def test_help_check_reads_manifests_but_not_private_sources_named_help(self) -> None:
        self.assertEqual(self.plan("apps/filament/web/manifest.json").checks, {"help", "site"})
        source = self.plan("apps/filament/web/src/help/page.ts")
        self.assertEqual(source.web, {"filament"})
        self.assertNotIn("help", source.checks)

    def test_capture_inputs_select_one_fresh_workshop_without_unrelated_owner_suites(self) -> None:
        for path in (
            "e2e/run-screenshots.sh",
            "e2e/screenshots.yaml",
            "e2e/site.capture.ts",
            "e2e/site.capture.product.ts",
            "e2e/fixtures/library-label.png",
            "apps/projects/help/revision-map.png",
            "apps/filament/help/library-label.png",
            "apps/printers/help/detail-desk-light.png",
            "site/src/assets/product/printers-phone-dark.png",
        ):
            with self.subTest(path=path):
                plan = self.plan(path)
                self.assertEqual(plan.sandboxes, ["screenshots"])
                self.assertFalse(plan.browser)
        self.assertEqual(
            self.plan("e2e/label-files.ts").sandboxes, ["screenshots", "filament-sqlite", "filament-postgres"]
        )
        self.assertEqual(self.plan("shared/web/foundation-tokens.css").sandboxes.count("screenshots"), 1)

    def test_site_pages_check_without_app_builds_and_follow_shared_inputs(self) -> None:
        self.assertEqual(
            self.plan("e2e/site.browser.ts"),
            Selection(checks=frozenset({"source", "browser-tooling", "site"})),
        )
        self.assertEqual(self.plan("site/src/pages/index.astro"), Selection(checks=frozenset({"site"})))
        # A Markdown page can hold links, and a package.json holds the scripts the docs name.
        for page in ("site/src/content/guide.md", "site/package.json"):
            self.assertEqual(self.plan(page), Selection(checks=frozenset({"docs", "site"})))
        for path in (
            "host/web/releases.ts",
            "shared/web/src/help/convert.ts",
            "shared/web/src/appearance.ts",
            "shared/web/tokens.css",
            "bun.lock",
        ):
            self.assertIn("site", self.plan(path).checks)

    def test_only_matching_tooling_and_package_inputs_select_their_work(self) -> None:
        for path, checks in (
            (".agents/setup", {"shell", "python"}),
            ("justfile", {"docs", "python"}),
            ("mise.toml", set()),
            ("tools/ci/attribution.py", {"python"}),
            (".github/workflows/attribution.yml", {"python", "workflows"}),
            ("biome.json", {"biome-config"}),
            ("apps/filament/service/api/v1.yaml", {"api", "site"}),
            ("apps/filament/service/api/spoolman/spoolman.yaml", {"api", "site"}),
            ("apps/filament/service/api/spoolman/clients/moonraker.yaml", {"api"}),
            ("deploy/compose/filament.settings.yaml", {"filament-package"}),
            ("deploy/compose/project-s3.yaml", {"project-storage"}),
            ("docker/filament-catalog.Dockerfile", {"catalog"}),
            ("scripts/filaments.ts", {"catalog-script", "source"}),
        ):
            with self.subTest(path=path):
                result = self.plan(path)
                self.assertEqual(result.checks, checks)
                self.assertEqual(result.coverage, [])
                self.assertEqual(result.browser, set())
        self.assertEqual(self.plan("deploy/compose/filament.settings.yaml").composed, ())
        self.assertEqual(self.plan("tools/ci/rwx.py"), FULL)
        self.assertEqual(self.plan("tools/ci/check_steps.py"), FULL)
        self.assertEqual(FULL.checks, CHECKS)
        self.assertEqual(set(INPUTS), CHECKS)
