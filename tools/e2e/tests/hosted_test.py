"""Exercise the hosted Bake and browser entry points without starting Docker."""

import os
import unittest
from unittest.mock import patch

from tools.e2e import hosted, sandbox
from tools.process import ROOT, ToolError

PROJECT = "prism3d-e2e-images-123-1"


class HostedSandbox(unittest.TestCase):
    def setUp(self) -> None:
        self.enterContext(patch.dict(os.environ, {sandbox.COMPOSED_IMAGE_PROJECT: PROJECT}, clear=True))

    def test_bake_and_playwright_use_the_same_sandbox_and_engine(self) -> None:
        for cell, args in (
            ("composed-sqlite", ["composed"]),
            ("composed-postgres", ["composed-postgres"]),
            ("screenshots", ["screenshots"]),
            ("printers-sqlite", ["printers", "--engine", "sqlite"]),
            ("printers-postgres", ["printers", "--engine", "postgres"]),
            ("filament-sqlite", ["standalone", "--engine", "sqlite", "--config", "owner.config.ts"]),
            ("filament-postgres", ["standalone", "--engine", "postgres", "--config", "owner.config.ts"]),
            ("projects-sqlite", ["projects", "--engine", "sqlite", "--config", "owner.config.ts"]),
            ("projects-postgres", ["projects", "--engine", "postgres", "--config", "owner.config.ts"]),
        ):
            with self.subTest(cell=cell), patch.object(hosted, "run") as build, patch.object(sandbox, "main") as test:
                self.assertEqual(hosted.main(["bake", cell]), 0)
                files = [part for path in sandbox.SUITES[args[0]].files for part in ("-f", path)]
                self.assertEqual(
                    build.call_args.args[0],
                    ["docker", "compose", "--env-file", "/dev/null", "-p", PROJECT, *files, "build", "--print"],
                )
                env = build.call_args.kwargs["env"]
                suite = sandbox.SUITES[args[0]]
                self.assertEqual(env[suite.ports[0]], "1")
                for key in suite.secrets:
                    self.assertEqual(env[key], "build-only")
                if args[0] == "printers":
                    self.assertEqual(
                        env["PRISM3D_E2E_PRINTERS_DIST"], str(ROOT / "host/web/dist-release/printers-only")
                    )
                test.return_value = 0
                self.assertEqual(hosted.main(["test", cell, "--reporter=line,json"]), 0)
                test.assert_called_once_with([*args, "--reporter=line,json"])
                test.return_value = 1
                self.assertNotEqual(hosted.main(["test", cell]), 0)

    def test_cannot_substitute_a_local_suite_or_silently_rebuild_without_image_tags(self) -> None:
        with patch.object(sandbox, "main") as test, patch.object(hosted, "run") as build:
            for cell in ("printers", "printers-mixed", "settings-postgres", "composed", "composed-mixed"):
                self.assertNotEqual(hosted.main(["test", cell]), 0)
            del os.environ[sandbox.COMPOSED_IMAGE_PROJECT]
            for action in ("test", "bake"):
                self.assertNotEqual(hosted.main([action, "printers-sqlite"]), 0)
            build.assert_not_called()
            test.assert_not_called()

    def test_printers_only_builds_its_publications_and_propagates_failure(self) -> None:
        with patch.object(hosted, "run") as build:
            self.assertEqual(hosted.main(["printers-web"]), 0)
            self.assertEqual(
                [call.args[0] for call in build.call_args_list],
                [
                    ["bun", "run", "--cwd", "apps/printers/web", "build"],
                    ["bun", "run", "--cwd", "apps/settings/web", "build"],
                    ["bun", "run", "--cwd", "apps/help/web", "build"],
                    ["bun", "run", "--filter", "@prism3d/host", "build:printers-only"],
                ],
            )
            build.side_effect = [None, None, ToolError("publication failed")]
            self.assertNotEqual(hosted.main(["printers-web"]), 0)
