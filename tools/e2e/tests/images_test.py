"""Exercise the Actions build matrix and its same-run handoff without a Docker daemon."""

import json
import os
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.changes import FULL
from tools.e2e import images, sandbox
from tools.process import ROOT, ToolError, run
from tools.workflows import load, step


def compose(name: str, project: str) -> str:
    targets = {}
    for service in sandbox.SUITES[name].prebuilt_services:
        stage = "prism3d-usb" if name == "printers" and service == "prism3d" else service
        targets[service] = {
            "context": str(ROOT),
            "dockerfile": str(ROOT / "Dockerfile"),
            "tags": [f"{project}-{service}"],
            "target": stage,
        }
    return json.dumps({"target": targets})


class ActionsImages(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = Path(self.enterContext(TemporaryDirectory()))
        self.env = {
            "RUNNER_TEMP": str(self.temp),
            "GITHUB_RUN_ID": "123",
            "GITHUB_SHA": "a" * 40,
            "GITHUB_OUTPUT": str(self.temp / "outputs"),
            "E2E_SUITES": FULL.outputs()["e2e-suites"],
            sandbox.COMPOSED_IMAGE_PROJECT: "prism3d-e2e-images-123-1-composed-postgres",
        }
        self.enterContext(patch.dict(os.environ, self.env))
        self.compose = self.enterContext(patch("tools.e2e.hosted.bake", side_effect=compose))
        self.docker = self.enterContext(patch("tools.e2e.images.run"))

    def test_plans_share_targets_but_preserve_the_usb_override_and_identity_boundary(self) -> None:
        for cell, expected in (
            ("printers-sqlite", ["workshop"]),
            ("projects-postgres", ["identity", "projects"]),
            ("filament-sqlite", ["filament"]),
            ("composed-sqlite", ["projects", "workshop"]),
            ("composed-postgres", ["projects", "workshop"]),
            ("screenshots", ["projects", "workshop"]),
        ):
            self.assertEqual(images.groups([cell]), expected)
        self.assertEqual(images.groups([]), [])
        self.assertEqual(images.groups(FULL.sandboxes), ["filament", "identity", "projects", "workshop"])
        with self.assertRaises(ToolError):
            images.build_plan("identity", ["composed-postgres"])
        builds = images.build_plan("workshop", FULL.sandboxes)
        self.assertCountEqual(
            [t["target"] for t in builds["target"].values()], ["prism3d", "prism3d-usb", "workshop-schema", "mocks"]
        )
        self.assertEqual(self.compose.call_count, 4)
        self.assertEqual(len(images.build_plan("projects", FULL.sandboxes)["target"]), 1)

    def test_compose_changes_or_another_merge_or_run_cannot_select_the_previous_tag(self) -> None:
        def tag() -> str:
            return str(images.targets("projects")["projects"]["tags"][0])

        original = tag()
        with patch.dict(os.environ, GITHUB_RUN_ATTEMPT="2"):
            self.assertEqual(tag(), original)
        for key in ("GITHUB_SHA", "GITHUB_RUN_ID"):
            with patch.dict(os.environ, {key: "456"}):
                self.assertNotEqual(tag(), original)
        plan = json.loads(compose("projects", images.project()))
        self.compose.side_effect = None
        plan["target"]["projects"]["args"] = {"build": "other"}
        self.compose.return_value = json.dumps(plan)
        self.assertNotEqual(tag(), original)
        del plan["target"]["identity-host"]
        self.compose.return_value = json.dumps(plan)
        with self.assertRaises(ToolError):
            tag()

    def test_record_select_and_load_only_the_required_producer_ids(self) -> None:
        job = load(".github/workflows/repo.yml")["jobs"]["images"]
        record = step(job, step_id="record")
        output = Path(self.env["GITHUB_OUTPUT"])
        groups = json.loads(FULL.outputs()["image-groups"])
        self.assertCountEqual(job["outputs"], groups)
        for i, group in enumerate(groups, 1):
            env = {**os.environ, "GROUP": group, "ARTIFACT_ID": str(i)}
            run(["bash", "-e", "-c", record["run"]], env=env)
        ids = dict(line.split("=") for line in output.read_text().splitlines())
        with patch.dict(os.environ, IMAGE_ARTIFACTS=json.dumps(ids)):
            images.execute("select", "composed-postgres")
        self.assertEqual(output.read_text().splitlines()[-1], "ids=3,4")
        for invalid in ("", "0", "3", "123,456", "1\nextra=bad"):
            with self.assertRaises(ToolError):
                images.artifact_ids("composed-postgres", {**ids, "workshop": invalid})
        del ids["projects"]
        with self.assertRaises(ToolError):
            images.artifact_ids("composed-postgres", ids)

    def test_restore_requires_each_archive_and_never_falls_back_to_a_build(self) -> None:
        directory = self.temp / "images"
        directory.mkdir()
        archive = directory / "filament.tar"
        for bad in (None, "foreign.tar", "filament.tar"):
            if bad:
                (directory / bad).symlink_to(self.temp / "other")
            with self.assertRaises(ToolError):
                images.execute("restore", "filament-sqlite")
            self.docker.assert_not_called()
            if bad:
                (directory / bad).unlink()

        images.execute("plan", "filament")
        images.execute("save", "filament")
        tag = self.docker.call_args.args[0][-1]
        archive.touch()
        for engine in ("sqlite", "postgres"):
            images.execute("restore", f"filament-{engine}")
            self.assertEqual(self.docker.call_args_list[-2].args[0], ["docker", "image", "load", "--input", archive])
            destination = self.env[sandbox.COMPOSED_IMAGE_PROJECT]
            self.assertEqual(self.docker.call_args.args[0], ["docker", "tag", "--", tag, f"{destination}-filament"])
        self.docker.side_effect = ToolError("invalid image")
        with self.assertRaises(ToolError):
            images.execute("restore", "filament-postgres")
