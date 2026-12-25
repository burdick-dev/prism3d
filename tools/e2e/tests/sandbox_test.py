import socket
import unittest
from subprocess import CompletedProcess
from unittest.mock import patch

from tools.e2e.sandbox import (
    COMPOSED_IMAGE_PROJECT,
    SUITES,
    Sandbox,
    main,
    project_name,
    published,
    setup_code,
    take_turn,
    unused_ports,
)
from tools.process import ROOT, ToolError


class Names(unittest.TestCase):
    def test_two_runs_of_a_suite_do_not_share_a_project(self) -> None:
        self.assertNotEqual(project_name("bundled"), project_name("bundled"))


class Files(unittest.TestCase):
    def test_every_suite_names_compose_files_that_exist(self) -> None:
        for name, suite in SUITES.items():
            for file in suite.files:
                with self.subTest(suite=name, file=file):
                    self.assertTrue((ROOT / file).is_file())

    def test_composed_uses_the_bundle_but_selects_its_own_browser_suite(self) -> None:
        composed = SUITES["composed"]
        self.assertEqual(composed.files, SUITES["bundled"].files)
        self.assertNotEqual(composed.config, SUITES["bundled"].config)
        self.assertTrue((ROOT / "e2e" / composed.config).is_file())

    def test_composed_database_choices_keep_the_same_browser_scenario(self) -> None:
        base = SUITES["composed"]
        for name, overlay in (
            ("composed-postgres", "deploy/compose/postgres.yaml"),
            ("composed-mixed", "e2e/mixed-postgres.yaml"),
        ):
            with self.subTest(suite=name):
                suite = SUITES[name]
                self.assertEqual(suite.files, ("compose.yaml", overlay, "e2e/compose.yaml"))
                self.assertEqual((suite.config, suite.setup_code), (base.config, base.setup_code))

    def test_printers_engines_share_the_scenarios_but_not_the_project_or_database(self) -> None:
        with patch.dict("os.environ", {"PRISM3D_E2E_ENGINE": "postgres"}):
            default = Sandbox("printers", None)
            sqlite = Sandbox("printers", None, "sqlite")
            postgres = Sandbox("printers", None, "postgres")
        self.assertEqual(default.suite, sqlite.suite)
        self.assertNotEqual(sqlite.project, postgres.project)
        self.assertEqual(sqlite.suite.files, SUITES["printers"].files)
        self.assertEqual(postgres.suite.files, (*sqlite.suite.files, "e2e/printers-postgres.yaml"))
        self.assertTrue((ROOT / postgres.suite.files[-1]).is_file())
        for engine, sandbox in (("sqlite", sqlite), ("postgres", postgres)):
            self.assertEqual(sandbox.env["PRISM3D_E2E_ENGINE"], engine)
            self.assertEqual(sandbox.suite.config, "owner.config.ts")
            self.assertEqual(sandbox.suite.setup_code, ("PRINTERS_SETUP_CODE", "prism3d"))
            self.assertEqual(sandbox.suite.prebuilt_services, ("prism3d", "workshop-schema", "mocks"))

    def test_standalone_overlays_and_image_tags_preserve_existing_local_suites(self) -> None:
        for name, overlay, services, config in (
            ("standalone", "deploy/compose/filament.postgres.yaml", ["filament"], "standalone.config.ts"),
            ("projects", "e2e/projects-postgres.yaml", ["identity-host", "projects"], "projects-standalone.config.ts"),
        ):
            for engine in ("sqlite", "postgres"):
                source = "prism3d-e2e-images-987-1"
                with (
                    self.subTest(owner=name, engine=engine),
                    patch.dict("os.environ", {COMPOSED_IMAGE_PROJECT: source}, clear=True),
                    patch("tools.e2e.sandbox.run") as run,
                ):
                    sandbox = Sandbox(name, "other-filament-build" if name == "standalone" else None, engine)
                    self.assertEqual(sandbox.suite.config, config)
                    self.assertEqual(sandbox.env["PRISM3D_E2E_ENGINE"], engine)
                    self.assertEqual(
                        sandbox.suite.files, SUITES[name].files + ((overlay,) if engine == "postgres" else ())
                    )
                    self.assertTrue((ROOT / overlay).is_file())
                    sandbox.build()
                    self.assertEqual(
                        [call.args[0] for call in run.call_args_list],
                        [["docker", "tag", "--", f"{source}-{s}", f"{sandbox.project}-{s}"] for s in services],
                    )


class Ports(unittest.TestCase):
    def test_ports_are_distinct_and_free(self) -> None:
        ports = unused_ports(4)
        self.assertEqual(len(set(ports)), 4)
        for port in ports:
            with socket.socket() as probe:
                probe.bind(("127.0.0.1", port))

    def test_the_public_address_uses_the_chosen_port(self) -> None:
        self.assertEqual(
            published(SUITES["bundled"], [41000, 41001]),
            {
                "PRISM3D_E2E_PORT": "41000",
                "PRISM3D_E2E_MOCKS_PORT": "41001",
                "PRISM3D_PUBLIC_URL": "http://localhost:41000",
            },
        )

    def test_a_suite_without_ports_still_gets_its_settings(self) -> None:
        self.assertEqual(published(SUITES["ingress"], [])["FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE"], "false")

    def test_composed_does_not_inherit_external_search_provider_settings(self) -> None:
        with patch.dict("os.environ", {"PROJECT_DISCOVER_KEY": "outside-sandbox", "PROJECT_SERPER_ENABLED": "true"}):
            env = Sandbox("composed", None).env
            self.assertEqual(env["PROJECT_DISCOVER_KEY"], "")
            self.assertEqual(env["PROJECT_SERPER_ENABLED"], "false")

    def test_printers_owner_uses_both_disposable_ports_and_only_the_test_camera(self) -> None:
        chosen = published(SUITES["printers"], [41000, 41001])
        self.assertEqual(
            chosen,
            {
                "PRISM3D_E2E_PORT": "41000",
                "PRISM3D_E2E_MOCKS_PORT": "41001",
                "PRISM3D_PUBLIC_URL": "http://localhost:41000",
                "PRISM3D_E2E_USB_PATTERN": "true",
            },
        )


class Building(unittest.TestCase):
    def test_a_build_has_every_port_variable_before_the_ports_are_chosen(self) -> None:
        for name, suite in SUITES.items():
            with self.subTest(suite=name), patch.dict("os.environ", clear=True), patch("tools.e2e.sandbox.run") as run:
                Sandbox(name, None).build()
                given = run.call_args.kwargs["env"]
                for port in suite.ports:
                    # Compose refuses port 0.
                    self.assertGreater(int(given.get(port, 0)), 0, port)

    def test_composed_retags_loaded_images_without_building_or_removing_them(self) -> None:
        source = "prism3d-e2e-images-123-1"
        for name in ("composed", "composed-postgres", "composed-mixed"):
            with (
                self.subTest(suite=name),
                patch.dict("os.environ", {COMPOSED_IMAGE_PROJECT: source}, clear=True),
                patch("tools.e2e.sandbox.run") as run,
            ):
                sandbox = Sandbox(name, None)
                sandbox.build()
                self.assertEqual(
                    [call.args[0] for call in run.call_args_list],
                    [
                        ["docker", "tag", "--", f"{source}-{service}", f"{sandbox.project}-{service}"]
                        for service in ("prism3d", "workshop-schema", "projects", "mocks")
                    ],
                )

    def test_composed_refuses_to_use_a_non_sandbox_image_project(self) -> None:
        with (
            patch.dict("os.environ", {COMPOSED_IMAGE_PROJECT: "prism3d"}, clear=True),
            patch("tools.e2e.sandbox.run") as run,
        ):
            with self.assertRaisesRegex(ToolError, "must name a prism3d-e2e-images-"):
                Sandbox("composed", None).build()
            run.assert_not_called()


class SetupCode(unittest.TestCase):
    def test_a_restarted_service_replaces_its_code(self) -> None:
        self.assertEqual(setup_code("a | Setup code: AAAA-1111\na | Setup code: BBBB-2222\n"), "BBBB-2222")

    def test_a_log_without_a_code_has_none(self) -> None:
        self.assertIsNone(setup_code("filament-1 | listening"))


class Turns(unittest.TestCase):
    def test_a_second_run_waits_until_the_first_is_done(self) -> None:
        [port] = unused_ports(1)
        first, second = socket.socket(), socket.socket()
        self.addCleanup(first.close)
        self.addCleanup(second.close)
        take_turn(first, port)
        pauses: list[float] = []

        def finish_first(seconds: float) -> None:
            pauses.append(seconds)
            first.close()

        take_turn(second, port, pause=finish_first)
        self.assertEqual(len(pauses), 1)
        self.assertEqual(second.getsockname()[1], port)

    def test_a_run_that_never_ends_is_reported(self) -> None:
        [port] = unused_ports(1)
        with socket.socket() as first, socket.socket() as second:
            take_turn(first, port)
            with self.assertRaises(ToolError):
                take_turn(second, port, wait=0)


class WorkshopProfiles(unittest.TestCase):
    def setUp(self) -> None:
        self.enterContext(patch.dict("os.environ", {"PRISM3D_SESSION_KEY": "outside"}, clear=True))
        self.enterContext(patch("tools.e2e.sandbox.exit_on_signals"))
        self.enterContext(patch("tools.e2e.sandbox.signal.signal"))
        self.enterContext(patch("tools.e2e.sandbox.take_turn"))
        self.enterContext(
            patch("tools.e2e.sandbox.unused_ports", side_effect=[[41001, 41002], [42001, 42002], [43001, 43002]])
        )
        self.run_tool = self.enterContext(patch("tools.e2e.sandbox.run"))
        self.run_tool.return_value = CompletedProcess([], 0, stdout="Setup code: AAA-BBB")
        self.builds = self.enterContext(patch.object(Sandbox, "build_inputs"))
        self.full = dict.fromkeys(SUITES["composed"].prebuilt_services, "same-build")
        self.reduced = dict.fromkeys(SUITES["without-projects"].prebuilt_services, "same-build")
        self.builds.side_effect = [self.full, self.reduced, self.full]

    def test_reduced_profiles_share_candidate_images_but_not_runtime_state(self) -> None:
        self.assertEqual(main(["composed-postgres"]), 0)
        calls = self.run_tool.call_args_list
        starts = [call for call in calls if "up" in call.args[0]]
        self.assertEqual(len(starts), 3)
        keys = {call.kwargs["env"]["PRISM3D_SESSION_KEY"] for call in starts}
        self.assertEqual(len(keys), 3)
        self.assertNotIn("outside", keys)
        full, absent, retained = [call.kwargs["env"]["COMPOSE_PROJECT_NAME"] for call in starts]
        self.assertEqual(len({full, absent, retained}), 3)
        for start, overlays in zip(
            starts,
            [
                ["e2e/compose.yaml"],
                ["e2e/compose.yaml", "deploy/compose/no-projects.yaml"],
                ["deploy/compose/no-workflow.yaml", "e2e/compose.yaml"],
            ],
            strict=True,
        ):
            command = start.args[0]
            files = [command[i + 1] for i, value in enumerate(command) if value == "-f"]
            self.assertEqual(files, ["compose.yaml", "deploy/compose/postgres.yaml", *overlays])
            self.assertIn("--no-build", command)
        tags = [call.args[0][-2:] for call in calls if "tag" in call.args[0]]
        self.assertCountEqual(
            tags,
            [
                [f"{full}-{service}", f"{project}-{service}"]
                for project in (absent, retained)
                for service in ("prism3d", "workshop-schema", "mocks", "projects")
                if project != absent or service != "projects"
            ],
        )
        (test,) = [call for call in calls if "test" in call.args[0]]
        env = test.kwargs["env"]
        self.assertNotIn("PRISM3D_SESSION_KEY", env)
        self.assertEqual(env["PRISM3D_E2E_WITHOUT_PROJECTS_PROJECT"], absent)
        self.assertEqual(env["PRISM3D_E2E_WITHOUT_PROJECTS_PORT"], "42001")
        self.assertEqual(env["PRISM3D_E2E_WITHOUT_WORKFLOW_PROJECT"], retained)
        self.assertEqual(env["PRISM3D_E2E_WITHOUT_WORKFLOW_PORT"], "43001")

    def test_failed_reduced_start_removes_every_project_and_skips_playwright(self) -> None:
        with patch.object(Sandbox, "start", side_effect=[None, None, ToolError("start failed")]):
            self.assertEqual(main(["composed"]), 1)
        commands = [call.args[0] for call in self.run_tool.call_args_list]
        self.assertFalse(any("test" in command for command in commands))
        removed = [command[command.index("-p") + 1] for command in commands if "down" in command]
        self.assertEqual(
            [name.rsplit("-", 1)[0] for name in removed],
            ["prism3d-e2e-without-workflow", "prism3d-e2e-without-projects", "prism3d-e2e-composed"],
        )

    def test_different_build_cannot_borrow_workshop_images(self) -> None:
        self.builds.side_effect = [self.full, {**self.reduced, "prism3d": "other-build"}]
        self.assertEqual(main(["composed"]), 1)
        commands = [call.args[0] for call in self.run_tool.call_args_list]
        self.assertFalse(any("tag" in command or "test" in command for command in commands))
        self.assertEqual(sum("down" in command for command in commands), 1)

    def test_interaction_benchmark_uses_only_the_full_project(self) -> None:
        self.assertEqual(main(["composed", "--config", "interaction.config.ts"]), 0)
        self.assertEqual(sum("up" in call.args[0] for call in self.run_tool.call_args_list), 1)


class Arguments(unittest.TestCase):
    def test_playwright_failure_still_removes_the_selected_engine(self) -> None:
        def fail_test(command: list[str], **_kwargs: object) -> CompletedProcess[str]:
            if command[:3] == ["bunx", "playwright", "test"]:
                raise ToolError("test failure")
            return CompletedProcess(command, 0, stdout="")

        with (
            patch.dict("os.environ", {"PRISM3D_E2E_PRINTERS_DIST": "/dist"}, clear=True),
            patch("tools.e2e.sandbox.Path.is_file", return_value=True),
            patch("tools.e2e.sandbox.exit_on_signals"),
            patch("tools.e2e.sandbox.signal.signal"),
            patch("tools.e2e.sandbox.take_turn"),
            patch("tools.e2e.sandbox.Sandbox.start"),
            patch("tools.e2e.sandbox.run", side_effect=fail_test) as run,
        ):
            self.assertEqual(main(["printers", "--engine", "postgres", "--reporter=line,json"]), 1)

        build, test, cleanup = run.call_args_list[2:]
        self.assertEqual(build.args[0][-3:], ["-f", "e2e/printers-postgres.yaml", "build"])
        self.assertEqual(test.args[0], ["bunx", "playwright", "test", "-c", "owner.config.ts", "--reporter=line,json"])
        self.assertEqual(test.kwargs["env"]["PRISM3D_E2E_ENGINE"], "postgres")
        self.assertEqual(
            cleanup.args[0],
            [*build.args[0][:-1], "down", "--volumes", "--rmi", "local", "--remove-orphans", "--timeout", "2"],
        )

    def test_unsupported_engines_start_nothing(self) -> None:
        for argv in (["printers", "--engine"], ["printers", "--engine", "mixed"], ["ingress", "--engine", "postgres"]):
            with (
                self.subTest(argv=argv),
                patch.dict("os.environ", {"PRISM3D_E2E_PRINTERS_DIST": "/dist"}, clear=True),
                patch("tools.e2e.sandbox.Path.is_file", return_value=True),
                patch("tools.e2e.sandbox.run") as run,
            ):
                self.assertEqual(main(argv), 1)
                run.assert_not_called()

    def test_an_unknown_suite_starts_nothing(self) -> None:
        for argv in ([], ["workshop"]):
            with self.subTest(argv=argv):
                self.assertEqual(main(argv), 2)

    def test_printers_without_a_built_document_fails_before_starting_tools(self) -> None:
        with patch.dict("os.environ", {"PRISM3D_E2E_PRINTERS_DIST": ""}), patch("tools.e2e.sandbox.run") as run:
            self.assertEqual(main(["printers"]), 1)
        run.assert_not_called()
