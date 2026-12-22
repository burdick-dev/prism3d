import contextlib
import json
import os
import subprocess
import sys
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ghcr

SHA = "a" * 40
ALPHA = "0.1.0-alpha.9"
EDGE = f"sha-{SHA}"
DIGEST = "sha256:" + "b" * 64


class Publishing(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dist = Path(directory.name)

    def manifest(self, version):
        refs = dict.fromkeys(ghcr.references(version), DIGEST)
        (self.dist / "digests.json").write_text(json.dumps(refs))
        return refs

    def test_accepts_only_alpha_tags_and_main(self):
        self.assertEqual(ghcr.version_for("refs/heads/main", SHA), EDGE)
        self.assertEqual(ghcr.version_for(f"refs/tags/v{ALPHA}", SHA), ALPHA)
        for ref in (
            "refs/heads/release",
            "v0.1.0-alpha.1",
            "refs/tags/v1.0.0",
            "refs/tags/v1.0.0-alpha.0",
            "refs/tags/v1.0.0-alpha.01",
            "refs/tags/v1.0.0-alpha.1+extra",
            "refs/tags/v1.0.0-alpha.1\nother=x",
        ):
            with self.subTest(ref=ref), self.assertRaises(ValueError):
                ghcr.version_for(ref, SHA)

    def test_plan_refuses_unmerged_sources_and_moved_tags(self):
        tag = f"refs/tags/v{ALPHA}"
        with patch.object(ghcr, "run", return_value=SHA), patch("subprocess.run") as git:
            git.side_effect = subprocess.CalledProcessError(1, "git")
            with self.assertRaises(subprocess.CalledProcessError):
                ghcr.plan(tag, SHA)
            git.assert_called_once_with(
                ["git", "merge-base", "--is-ancestor", SHA, "origin/main"], check=True
            )
        with (
            patch.object(ghcr, "run", side_effect=[SHA, "c" * 40]),
            patch("subprocess.run"),
            self.assertRaisesRegex(ValueError, "tag"),
        ):
            ghcr.plan(tag, SHA)

    def test_bake_has_no_mutable_tags_or_shared_architecture(self):
        for arch in ghcr.ARCHES:
            for version in (ALPHA, EDGE):
                config = ghcr.bake(version, SHA, arch)
                self.assertEqual(len(config["group"]["default"]["targets"]), 4)
                for target, image in ghcr.IMAGES.items():
                    build = config["target"][target]
                    self.assertEqual(build["platforms"], [f"linux/{arch}"])
                    self.assertEqual(build["target"], target)
                    self.assertIn(f"name=ghcr.io/burdick-dev/{image},push-by-digest=true", build["output"][0])
                    self.assertEqual(build["attest"], ["type=provenance,mode=max", "type=sbom"])
                    self.assertEqual(
                        build["args"]["VITE_PRISM3D_RELEASE_TAG"], "" if version == EDGE else f"v{ALPHA}"
                    )

    def test_before_any_write_existing_versions_must_match(self):
        last = ghcr.references(ALPHA)[-1]
        with (
            patch("subprocess.run") as invoke,
            patch.object(ghcr, "index_commands", return_value={}),
            patch.object(ghcr, "chart_matches", return_value=False),
        ):

            def lookup(args, **kwargs):
                self.assertEqual(args[:2], ["oras", "resolve"])
                ref = args[2]
                return subprocess.CompletedProcess(
                    args, int(ref != last), stdout=DIGEST, stderr=f"Error: {ref}: not found"
                )

            invoke.side_effect = lookup
            with self.assertRaisesRegex(ValueError, "prism3d-postgres"):
                ghcr.assemble(ALPHA, SHA, self.dist)
            self.assertEqual(invoke.call_count, 7)
        for error in ("denied", "timeout", "404: service not found"):
            with (
                patch("subprocess.run", return_value=subprocess.CompletedProcess([], 1, stderr=error)),
                self.assertRaises(RuntimeError),
            ):
                ghcr.existing_digest(last)

    def test_retry_only_reuses_identical_image_indexes(self):
        for arch in ghcr.ARCHES:
            data = {target: {"containerimage.digest": DIGEST} for target in ghcr.IMAGES}
            (self.dist / f"{arch}.json").write_text(json.dumps(data))
        with (
            patch.object(ghcr, "existing_digest", return_value=DIGEST),
            patch("subprocess.run") as write,
            patch.object(ghcr, "check_attestations"),
            patch.object(ghcr, "run") as read,
        ):
            read.side_effect = ['{"layers": []}', '{"layers": [1]}']
            with self.assertRaisesRegex(ValueError, "Refusing"):
                ghcr.assemble(EDGE, SHA, self.dist)
            write.assert_not_called()
            read.side_effect = None
            read.return_value = '{"layers": [1]}'
            ghcr.assemble(EDGE, SHA, self.dist)
            self.assertEqual(write.call_count, 4)
            for call in write.call_args_list:
                self.assertEqual(call.args[0][:2], ["cosign", "sign"])

    def test_missing_sbom_or_wrong_revision_blocks_signing(self):
        vcs = {"revision": SHA, "source": ghcr.SOURCE + ".git"}
        metadata = {"buildkit_metadata": {"vcs": vcs}}
        slsa = {"SLSA": {"runDetails": {"metadata": metadata}}}
        reports = {f"linux/{arch}": slsa for arch in ghcr.ARCHES}
        sboms = {key: {"SPDX": {"name": "image"}} for key in reports}
        with patch.object(ghcr, "run") as inspect:
            inspect.side_effect = [json.dumps(reports), "{}"]
            with self.assertRaisesRegex(ValueError, "Missing SPDX"):
                ghcr.check_attestations("image", SHA)
            inspect.side_effect = [json.dumps(reports), json.dumps(sboms)]
            with self.assertRaisesRegex(ValueError, "provenance"):
                ghcr.check_attestations("image", "c" * 40)

    def test_public_check_pulls_eight_platforms_and_compares_chart_bytes(self):
        self.manifest(ALPHA)
        calls = []

        def pull(*args):
            calls.append(args)
            if args[:2] == ("helm", "pull"):
                name = args[2].split("/")[-1]
                (Path(args[-1]) / f"{name}-{ALPHA}.tgz").write_bytes(b"chart")

        for name in ghcr.CHARTS:
            (self.dist / f"{name}-{ALPHA}.tgz").write_bytes(b"chart")
        with patch.object(ghcr, "resolve", return_value=DIGEST), patch.object(ghcr, "run", side_effect=pull):
            with contextlib.redirect_stdout(None):
                ghcr.verify(ALPHA, self.dist)
            self.assertEqual(len(calls), 15)
            self.assertEqual(sum(call[:2] == ("cosign", "verify") for call in calls), 4)
            self.assertEqual(sum("linux/arm64" in call for call in calls), 4)
            self.assertEqual(sum("linux/amd64" in call for call in calls), 4)
            (self.dist / f"filament-{ALPHA}.tgz").write_bytes(b"changed")
            with contextlib.redirect_stdout(None), self.assertRaisesRegex(ValueError, "differs"):
                ghcr.verify(ALPHA, self.dist)

    def test_incomplete_private_or_replaced_packages_block_promotion(self):
        (self.dist / "digests.json").write_text("{}")
        with self.assertRaisesRegex(ValueError, "Missing"):
            ghcr.promote(ALPHA, self.dist)
        self.manifest(ALPHA)
        with (
            patch.object(ghcr, "resolve", side_effect=subprocess.CalledProcessError(1, "oras")),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            ghcr.verify(ALPHA, self.dist)
        with (
            patch.object(ghcr, "resolve", return_value="sha256:" + "c" * 64),
            self.assertRaisesRegex(ValueError, "changed"),
        ):
            ghcr.promote(ALPHA, self.dist)

    def test_delayed_jobs_cannot_roll_channels_back(self):
        for version, current, newer, channel in (
            (EDGE, SHA, "f" * 40, "edge"),
            (ALPHA, f"edge\n{ALPHA}\n0.1.0-alpha.8", f"{ALPHA}\n0.1.0-alpha.10", "alpha"),
        ):
            self.manifest(version)
            with patch.object(ghcr, "resolve", return_value=DIGEST), patch.object(ghcr, "run") as run:
                run.return_value = newer
                with self.assertRaises(ValueError):
                    ghcr.promote(version, self.dist)
                self.assertEqual(run.call_count, 1)
                run.return_value = current
                ghcr.promote(version, self.dist)
                tags = [call.args for call in run.call_args_list if call.args[:2] == ("oras", "tag")]
                self.assertEqual(len(tags), 4)
                for _, _, ref, tag in tags:
                    self.assertTrue(ref.endswith(f"@{DIGEST}"))
                    self.assertEqual(tag, channel)

    def test_write_commands_fail_closed_without_explicit_opt_in(self):
        for operation in ("assemble", "promote"):
            with (
                patch.dict(os.environ, {"GITHUB_REF": "refs/heads/main", "RELEASE_SHA": SHA}, clear=True),
                patch.object(sys, "argv", ["ghcr.py", operation]),
                self.assertRaisesRegex(ValueError, "disabled"),
            ):
                ghcr.main()
