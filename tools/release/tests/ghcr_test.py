import contextlib
import io
import json
import os
import subprocess
import unittest
from collections.abc import Iterator
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any
from unittest.mock import patch

from tools import process
from tools.process import ToolError
from tools.release import ghcr, products
from tools.release.ghcr import Reason, ReleaseError

SHA = "a" * 40
OTHER_SHA = "c" * 40
ALPHA = "2026.12.0-alpha.9"
TAG = f"refs/tags/v{ALPHA}"
DIGEST = "sha256:" + "b" * 64
OTHER_DIGEST = "sha256:" + "c" * 64
IMAGE_REPOS = [f"{ghcr.REGISTRY}/{name}" for name in ghcr.IMAGES.values()]
FILAMENT = frozenset({"filament"})
WORKSHOP = frozenset({"workshop"})
FILAMENT_REPO = "ghcr.io/burdick-dev/prism3d-filament"
FILAMENT_REFS = [f"{FILAMENT_REPO}:{ALPHA}", f"ghcr.io/burdick-dev/charts/filament:{ALPHA}"]
RELEASE_EVENT = {
    "GITHUB_REPOSITORY": "burdick-dev/prism3d",
    "GHCR_PUBLISH": "true",
    "GITHUB_EVENT_NAME": "push",
    "GITHUB_REF_TYPE": "tag",
    "GITHUB_REF_PROTECTED": "true",
}
CREATED = {"created": True, "deleted": False}


class Evidence(unittest.TestCase):
    def test_workshop_owns_its_backing_service_and_usb_image(self) -> None:
        self.assertEqual(
            products.references(ALPHA, WORKSHOP),
            [
                f"ghcr.io/burdick-dev/prism3d:{ALPHA}",
                f"ghcr.io/burdick-dev/prism3d-projects:{ALPHA}",
                f"ghcr.io/burdick-dev/prism3d-usb:{ALPHA}",
                f"ghcr.io/burdick-dev/charts/prism3d:{ALPHA}",
            ],
        )
        self.assertEqual(
            products.archives(ALPHA, WORKSHOP), [f"prism3d-{ALPHA}.tgz", f"prism3d-compose-{ALPHA}.tar.gz"]
        )

    def test_the_shared_chart_can_be_tracked_separately_from_the_application(self) -> None:
        postgres = frozenset({"postgres"})
        self.assertEqual(products.references(ALPHA, postgres), [f"ghcr.io/burdick-dev/charts/prism3d-postgres:{ALPHA}"])
        self.assertEqual(products.archives(ALPHA, postgres), [f"prism3d-postgres-{ALPHA}.tgz"])
        self.assertEqual(products.references(ALPHA, FILAMENT), FILAMENT_REFS)
        self.assertEqual(
            products.archives(ALPHA, FILAMENT), [f"filament-{ALPHA}.tgz", f"filament-compose-{ALPHA}.tar.gz"]
        )


class Publishing(unittest.TestCase):
    def setUp(self) -> None:
        self.enterContext(patch.object(process, "run", side_effect=AssertionError("Unexpected external command")))
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dist = Path(directory.name)
        self.writes: list[tuple[str, ...]] = []
        self.reads: list[tuple[str, ...]] = []

    def refusal(self) -> "contextlib.AbstractContextManager[Any]":
        return self.assertRaises(ReleaseError)

    def record_writes(self) -> "contextlib.AbstractContextManager[Any]":
        return patch.object(ghcr, "write", side_effect=lambda *command: self.writes.append(command))

    def manifest(self, version: str) -> dict[str, str]:
        refs = dict.fromkeys(ghcr.references(version), DIGEST)
        (self.dist / "digests.json").write_text(json.dumps(refs))
        return refs

    def native_builds(self) -> None:
        for arch in ghcr.ARCHES:
            data = {target: {"containerimage.digest": DIGEST} for target in ghcr.IMAGES}
            (self.dist / f"{arch}.json").write_text(json.dumps(data))

    def test_only_an_exact_alpha_tag_names_a_version(self) -> None:
        self.assertEqual(ghcr.version_for(TAG, SHA), ALPHA)
        self.assertEqual(ghcr.version_for("refs/tags/v2027.1.0-alpha.1", SHA), "2027.1.0-alpha.1")
        for ref in (
            "refs/heads/main",
            f"refs/heads/v{ALPHA}",
            f"v{ALPHA}",
            f"refs/tags/{ALPHA}",
            "refs/tags/v0.1.0-alpha.2",
            "refs/tags/v2026.0.0-alpha.1",
            "refs/tags/v2026.13.0-alpha.1",
            "refs/tags/v2026.09.0-alpha.1",
            "refs/tags/v2026.12.0",
            "refs/tags/v2026.12.0-beta.1",
            "refs/tags/v2026.12.0-alpha.0",
            "refs/tags/v2026.12.0-alpha.01",
            f"{TAG}+extra",
            f"{TAG}\nother=x",
            TAG + "1" * 128,
        ):
            with self.subTest(ref=ref), self.refusal() as refused:
                ghcr.version_for(ref, SHA)
            self.assertEqual(refused.exception.reason, Reason.NOT_AN_ALPHA_TAG)

    def test_a_shortened_commit_cannot_be_released(self) -> None:
        with self.refusal() as refused:
            ghcr.version_for(TAG, SHA[:12])
        self.assertEqual(refused.exception.reason, Reason.BAD_COMMIT)

    def test_planning_starts_only_from_the_push_that_created_a_protected_tag_here(self) -> None:
        ghcr.check_event(RELEASE_EVENT, CREATED)
        refused_events: list[tuple[dict[str, str], dict[str, bool], Reason]] = [
            ({"GITHUB_REPOSITORY": "someone/prism3d"}, CREATED, Reason.WRONG_REPOSITORY),
            ({"GHCR_PUBLISH": ""}, CREATED, Reason.PUBLISHING_DISABLED),
            ({"GITHUB_EVENT_NAME": "workflow_run"}, CREATED, Reason.NOT_A_NEW_PROTECTED_TAG),
            ({"GITHUB_REF_TYPE": "branch"}, CREATED, Reason.NOT_A_NEW_PROTECTED_TAG),
            ({"GITHUB_REF_PROTECTED": "false"}, CREATED, Reason.NOT_A_NEW_PROTECTED_TAG),
            ({}, {"created": False, "deleted": False}, Reason.NOT_A_NEW_PROTECTED_TAG),
            ({}, {"created": True, "deleted": True}, Reason.NOT_A_NEW_PROTECTED_TAG),
            ({}, {}, Reason.NOT_A_NEW_PROTECTED_TAG),
        ]
        for change, event, reason in refused_events:
            with self.subTest(change=change, event=event), self.refusal() as refused:
                ghcr.check_event({**RELEASE_EVENT, **change}, event)
            self.assertEqual(refused.exception.reason, reason)

    def plan(self, *, head: str = SHA, on_main: bool = True, tagged: str = SHA) -> str:
        commits = {("git", "rev-parse", "HEAD"): head, ("git", "rev-parse", f"{TAG}^{{commit}}"): tagged}
        with (
            patch.object(ghcr, "read", side_effect=lambda *command: commits[command]),
            patch.object(ghcr, "succeeds", return_value=on_main),
        ):
            return ghcr.plan(TAG, SHA)

    def test_a_plan_names_the_version_when_checkout_main_and_tag_agree(self) -> None:
        self.assertEqual(self.plan(), ALPHA)

    def test_a_plan_refuses_another_checkout_an_unmerged_commit_and_a_moved_tag(self) -> None:
        with self.refusal() as refused:
            self.plan(head=OTHER_SHA)
        self.assertEqual(refused.exception.reason, Reason.WRONG_CHECKOUT)
        with self.refusal() as refused:
            self.plan(on_main=False)
        self.assertEqual(refused.exception.reason, Reason.NOT_ON_MAIN)
        with self.refusal() as refused:
            self.plan(tagged=OTHER_SHA)
        self.assertEqual(refused.exception.reason, Reason.TAG_MOVED)

    def test_each_native_build_pushes_all_four_images_by_digest_with_no_tag(self) -> None:
        for arch in ghcr.ARCHES:
            config = ghcr.bake(ALPHA, SHA, arch)
            self.assertEqual(config["group"]["default"]["targets"], list(ghcr.IMAGES))
            for target, image in ghcr.IMAGES.items():
                build = config["target"][target]
                self.assertEqual(build["platforms"], [f"linux/{arch}"])
                self.assertEqual(build["target"], target)
                self.assertNotIn("tags", build)
                # Buildx reads this exact string, so the whole value is the contract.
                self.assertEqual(
                    build["output"],
                    [f"type=image,name=ghcr.io/burdick-dev/{image},push-by-digest=true,name-canonical=true,push=true"],
                )
                self.assertEqual(build["attest"], ["type=provenance,mode=max", "type=sbom"])
                self.assertEqual(build["args"]["VITE_PRISM3D_RELEASE_TAG"], f"v{ALPHA}")
                self.assertEqual(build["args"]["VITE_PRISM3D_VERSION"], ALPHA)
                self.assertEqual(build["labels"]["org.opencontainers.image.version"], ALPHA)
                self.assertEqual(build["args"]["VITE_PRISM3D_BUILD"], SHA)
                self.assertEqual(build["labels"]["org.opencontainers.image.revision"], SHA)

    def test_an_unknown_architecture_is_not_baked(self) -> None:
        with self.refusal() as refused:
            ghcr.bake(ALPHA, SHA, "riscv64")
        self.assertEqual(refused.exception.reason, Reason.UNKNOWN_ARCHITECTURE)

    def test_only_the_selected_native_targets_are_built(self) -> None:
        for units, targets in (
            (WORKSHOP, {"prism3d", "projects", "prism3d-usb"}),
            (FILAMENT, {"filament"}),
            (FILAMENT | {"postgres"}, {"filament"}),
        ):
            for arch in ("amd64", "arm64"):
                with self.subTest(units=units, arch=arch):
                    config = ghcr.bake(ALPHA, SHA, arch, units)
                    self.assertEqual(set(config["target"]), targets)
                    self.assertEqual(set(config["group"]["default"]["targets"]), targets)

    def test_no_product_or_an_unknown_unit_cannot_start_a_release_step(self) -> None:
        for units in (frozenset(), frozenset({"postgres"}), WORKSHOP | {"projects"}):
            with self.subTest(units=units), self.record_writes():
                with self.refusal():
                    ghcr.bake(ALPHA, SHA, "amd64", units)
                with self.refusal():
                    ghcr.assemble(ALPHA, SHA, self.dist, units)
                with self.refusal():
                    ghcr.verify(ALPHA, self.dist, units)
                with self.refusal():
                    ghcr.promote(ALPHA, self.dist, units)
                self.assertEqual(self.writes, [])
                self.assertEqual(list(self.dist.iterdir()), [])

    def test_an_unused_tag_has_no_digest_and_a_published_one_has_its_own(self) -> None:
        ref = ghcr.references(ALPHA)[0]
        unused = subprocess.CompletedProcess([], 1, stdout="", stderr=f"Error: {ref}: not found\n")
        with patch.object(process, "run", return_value=unused):
            self.assertIsNone(ghcr.existing_digest(ref))
        published = subprocess.CompletedProcess([], 0, stdout=f"{DIGEST}\n", stderr="")
        with patch.object(process, "run", return_value=published):
            self.assertEqual(ghcr.existing_digest(ref), DIGEST)

    def test_a_registry_that_cannot_answer_is_not_taken_for_an_unused_tag(self) -> None:
        ref = ghcr.references(ALPHA)[-1]
        for error in ("denied", "timeout", "404: service not found"):
            failed = subprocess.CompletedProcess([], 1, stdout="", stderr=error)
            with self.subTest(error=error), patch.object(process, "run", return_value=failed):
                with self.refusal() as refused:
                    ghcr.existing_digest(ref)
                self.assertEqual(refused.exception.reason, Reason.REGISTRY_UNREADABLE)

    def test_every_destination_is_checked_before_any_write(self) -> None:
        last = ghcr.references(ALPHA)[-1]
        checked: list[str] = []

        def existing(ref: str) -> str | None:
            checked.append(ref)
            return DIGEST if ref == last else None

        with (
            self.record_writes(),
            patch.object(ghcr, "index_commands", return_value={}),
            patch.object(ghcr, "existing_digest", side_effect=existing),
            patch.object(ghcr, "chart_matches", return_value=False),
            self.refusal() as refused,
        ):
            ghcr.assemble(ALPHA, SHA, self.dist)
        self.assertEqual(refused.exception.reason, Reason.WOULD_REPLACE)
        self.assertEqual(refused.exception.subject, last)
        self.assertEqual(checked, ghcr.references(ALPHA))
        self.assertEqual(self.writes, [])

    def test_a_retry_refuses_a_published_index_that_differs(self) -> None:
        self.native_builds()
        answers = iter(['{"layers": []}', '{"layers": [1]}'])
        with (
            self.record_writes(),
            patch.object(ghcr, "existing_digest", return_value=DIGEST),
            patch.object(ghcr, "chart_matches", return_value=True),
            patch.object(ghcr, "check_attestations"),
            patch.object(ghcr, "read", side_effect=lambda *_: next(answers)),
            self.refusal() as refused,
        ):
            ghcr.assemble(ALPHA, SHA, self.dist)
        self.assertEqual(refused.exception.reason, Reason.WOULD_REPLACE)
        self.assertEqual(self.writes, [])

    def test_a_retry_reuses_identical_packages_and_only_signs_them(self) -> None:
        self.native_builds()
        with (
            self.record_writes(),
            patch.object(ghcr, "existing_digest", return_value=DIGEST),
            patch.object(ghcr, "chart_matches", return_value=True),
            patch.object(ghcr, "check_attestations"),
            patch.object(ghcr, "read", return_value='{"layers": [1]}'),
        ):
            ghcr.assemble(ALPHA, SHA, self.dist)
        self.assertEqual(self.writes, [("cosign", "sign", "--yes", f"{repo}@{DIGEST}") for repo in IMAGE_REPOS])
        recorded = json.loads((self.dist / "digests.json").read_text())
        self.assertEqual(recorded, dict.fromkeys(ghcr.references(ALPHA), DIGEST))

    def test_a_filament_retry_after_a_chart_failure_reuses_the_index_and_finishes_only_filament(self) -> None:
        for arch, value in (("amd64", DIGEST), ("arm64", OTHER_DIGEST)):
            (self.dist / f"{arch}.json").write_text(json.dumps({"filament": {"containerimage.digest": value}}))
        chart = self.dist / f"filament-{ALPHA}.tgz"
        chart.write_bytes(b"chart")
        published: dict[str, str] = {}
        index, chart_ref = FILAMENT_REFS

        def publish(*command: str) -> None:
            self.writes.append(command)
            if command[0] == "docker":
                self.assertEqual(command[5], index)
                self.assertEqual(command[-4:-2], (f"{FILAMENT_REPO}@{DIGEST}", f"{FILAMENT_REPO}@{OTHER_DIGEST}"))
                Path(command[-1]).write_text(json.dumps({"containerimage.descriptor": {"digest": DIGEST}}))
                published[index] = DIGEST
            if command[0] == "helm":
                raise ToolError("interrupted upload")

        with (
            patch.object(ghcr, "existing_digest", side_effect=published.get),
            patch.object(ghcr, "check_attestations"),
            patch.object(ghcr, "read", return_value='{"layers": [1]}'),
        ):
            with patch.object(ghcr, "write", side_effect=publish), self.assertRaises(ToolError):
                ghcr.assemble(ALPHA, SHA, self.dist, FILAMENT)
            self.assertFalse((self.dist / "digests.json").exists())
            sign = ("cosign", "sign", "--yes", f"{FILAMENT_REPO}@{DIGEST}")
            push = ("helm", "push", str(chart), "oci://ghcr.io/burdick-dev/charts")
            self.assertEqual(self.writes[1:], [sign, push])
            self.writes.clear()
            with self.record_writes(), patch.object(ghcr, "resolve", return_value=OTHER_DIGEST):
                ghcr.assemble(ALPHA, SHA, self.dist, FILAMENT)
        self.assertEqual(self.writes, [sign, push])
        recorded = json.loads((self.dist / "digests.json").read_text())
        self.assertEqual(recorded, {index: DIGEST, chart_ref: OTHER_DIGEST})

    def attestations(self, revision: str, sboms: dict[str, Any]) -> None:
        vcs = {"revision": revision, "source": ghcr.SOURCE + ".git"}
        slsa = {"SLSA": {"runDetails": {"metadata": {"buildkit_metadata": {"vcs": vcs}}}}}
        answers = iter([json.dumps({f"linux/{arch}": slsa for arch in ghcr.ARCHES}), json.dumps(sboms)])
        with patch.object(ghcr, "read", side_effect=lambda *_: next(answers)):
            ghcr.check_attestations("image", SHA)

    def test_an_image_built_from_this_commit_with_an_sbom_may_be_signed(self) -> None:
        self.attestations(SHA, {f"linux/{arch}": {"SPDX": {"name": "image"}} for arch in ghcr.ARCHES})

    def test_a_missing_sbom_or_another_revision_blocks_signing(self) -> None:
        with self.refusal() as refused:
            self.attestations(SHA, {"linux/amd64": {"SPDX": {"name": "image"}}})
        self.assertEqual(refused.exception.reason, Reason.MISSING_SBOM)
        with self.refusal() as refused:
            self.attestations(OTHER_SHA, {f"linux/{arch}": {"SPDX": {"name": "image"}} for arch in ghcr.ARCHES})
        self.assertEqual(refused.exception.reason, Reason.WRONG_PROVENANCE)

    @contextlib.contextmanager
    def public_registry(self) -> Iterator[None]:
        def pull(*command: str) -> str:
            self.reads.append(command)
            if command[:2] == ("helm", "pull"):
                name = command[2].split("/")[-1]
                (Path(command[-1]) / f"{name}-{ALPHA}.tgz").write_bytes(b"chart")
            return ""

        with patch.object(ghcr, "resolve", return_value=DIGEST), patch.object(ghcr, "read", side_effect=pull):
            yield

    def test_the_public_check_verifies_every_image_on_both_platforms_and_every_chart(self) -> None:
        self.manifest(ALPHA)
        for name in ghcr.CHARTS:
            (self.dist / f"{name}-{ALPHA}.tgz").write_bytes(b"chart")
        with self.public_registry():
            public = ghcr.verify(ALPHA, self.dist)
        self.assertEqual(public, ghcr.references(ALPHA))
        verified = [command[2] for command in self.reads if command[:2] == ("cosign", "verify")]
        self.assertEqual(verified, [f"{repo}@{DIGEST}" for repo in IMAGE_REPOS])
        identities = {command[4] for command in self.reads if command[:2] == ("cosign", "verify")}
        self.assertEqual(identities, {f"{ghcr.SOURCE}/.github/workflows/publish.yml@refs/tags/v{ALPHA}"})
        copied = {(command[5], command[4]) for command in self.reads if command[:2] == ("oras", "cp")}
        expected = {(f"{repo}@{DIGEST}", f"linux/{arch}") for repo in IMAGE_REPOS for arch in ghcr.ARCHES}
        self.assertEqual(copied, expected)

    def test_a_published_chart_that_differs_from_the_download_is_not_public(self) -> None:
        self.manifest(ALPHA)
        for name in ghcr.CHARTS:
            (self.dist / f"{name}-{ALPHA}.tgz").write_bytes(b"chart")
        (self.dist / f"filament-{ALPHA}.tgz").write_bytes(b"changed")
        with self.public_registry(), self.refusal() as refused:
            ghcr.verify(ALPHA, self.dist)
        self.assertEqual(refused.exception.reason, Reason.CHART_DIFFERS)
        self.assertEqual(refused.exception.subject, f"{ghcr.REGISTRY}/charts/filament:{ALPHA}")

    def test_public_verification_accepts_only_the_selected_artifacts(self) -> None:
        units = FILAMENT | {"postgres"}
        refs = [*FILAMENT_REFS, f"ghcr.io/burdick-dev/charts/prism3d-postgres:{ALPHA}"]
        for chart in ("filament", "prism3d-postgres"):
            (self.dist / f"{chart}-{ALPHA}.tgz").write_bytes(b"chart")
        (self.dist / "digests.json").write_text(json.dumps(dict.fromkeys(refs, DIGEST)))
        with self.public_registry():
            self.assertEqual(ghcr.verify(ALPHA, self.dist, units), refs)
        copies = {(cmd[4], cmd[5]) for cmd in self.reads if cmd[:2] == ("oras", "cp")}
        self.assertEqual(copies, {(f"linux/{arch}", f"{FILAMENT_REPO}@{DIGEST}") for arch in ("amd64", "arm64")})
        self.assertEqual([cmd[2] for cmd in self.reads if cmd[0] == "cosign"], [f"{FILAMENT_REPO}@{DIGEST}"])
        with self.record_writes(), self.refusal() as refused:
            ghcr.promote(ALPHA, self.dist, FILAMENT)
        self.assertEqual(refused.exception.reason, Reason.INCOMPLETE_MANIFEST)
        self.assertEqual(self.writes, [])

    def test_an_incomplete_private_or_replaced_release_is_not_promoted(self) -> None:
        (self.dist / "digests.json").write_text("{}")
        with self.record_writes():
            with self.refusal() as refused:
                ghcr.promote(ALPHA, self.dist)
            self.assertEqual(refused.exception.reason, Reason.INCOMPLETE_MANIFEST)
            self.manifest(ALPHA)
            with patch.object(ghcr, "resolve", side_effect=ToolError("oras exited 1")), self.assertRaises(ToolError):
                ghcr.promote(ALPHA, self.dist)
            with patch.object(ghcr, "resolve", return_value=OTHER_DIGEST), self.refusal() as refused:
                ghcr.promote(ALPHA, self.dist)
            self.assertEqual(refused.exception.reason, Reason.DIGEST_CHANGED)
        self.assertEqual(self.writes, [])

    def test_the_newest_alpha_is_chosen_by_number_not_by_spelling(self) -> None:
        for older, newer in (
            ("0.1.0-alpha.1", "2026.12.0-alpha.1"),
            ("2026.12.0-alpha.9", "2026.12.0-alpha.10"),
            ("2026.12.9-alpha.3", "2026.12.10-alpha.1"),
            ("2026.9.1-alpha.3", "2026.10.0-alpha.1"),
            ("2026.12.1-alpha.3", "2027.1.0-alpha.1"),
        ):
            with self.subTest(older=older, newer=newer):
                self.assertEqual(ghcr.newest(["alpha", newer, older, "latest"]), newer)
        self.assertIsNone(ghcr.newest(["alpha", "2026.12.0", "2026.13.0-alpha.1", "2027.1.0-beta.1"]))

    def promote(self, tags: str) -> None:
        self.manifest(ALPHA)
        with (
            self.record_writes(),
            patch.object(ghcr, "resolve", return_value=DIGEST),
            patch.object(ghcr, "read", return_value=tags),
        ):
            ghcr.promote(ALPHA, self.dist)

    def test_a_delayed_job_cannot_roll_alpha_back(self) -> None:
        with self.refusal() as refused:
            self.promote(f"{ALPHA}\n2026.12.0-alpha.10")
        self.assertEqual(refused.exception.reason, Reason.WOULD_MOVE_BACK)
        self.assertEqual(self.writes, [])

    def test_a_newer_usb_image_blocks_every_workshop_alias_before_the_first_write(self) -> None:
        refs = ghcr.references(ALPHA, WORKSHOP)
        (self.dist / "digests.json").write_text(json.dumps(dict.fromkeys(refs, DIGEST)))
        tags = {
            "ghcr.io/burdick-dev/prism3d": ALPHA,
            "ghcr.io/burdick-dev/prism3d-projects": ALPHA,
            "ghcr.io/burdick-dev/prism3d-usb": f"{ALPHA}\n2027.1.0-alpha.1",
        }
        with (
            self.record_writes(),
            patch.object(ghcr, "resolve", return_value=DIGEST),
            patch.object(ghcr, "read", side_effect=lambda *command: tags[command[-1]]),
            self.refusal() as refused,
        ):
            ghcr.promote(ALPHA, self.dist, WORKSHOP)
        self.assertEqual(refused.exception.reason, Reason.WOULD_MOVE_BACK)
        self.assertEqual(self.writes, [])

    def test_filament_promotes_against_its_own_tag_history_only(self) -> None:
        (self.dist / "digests.json").write_text(json.dumps(dict.fromkeys(FILAMENT_REFS, DIGEST)))
        tags = {("oras", "repo", "tags", FILAMENT_REPO): f"{ALPHA}\n2027.1.0-beta.1"}
        with (
            self.record_writes(),
            patch.object(ghcr, "resolve", return_value=DIGEST),
            patch.object(ghcr, "read", side_effect=lambda *command: tags[command]),
        ):
            ghcr.promote(ALPHA, self.dist, FILAMENT)
        self.assertEqual(self.writes, [("oras", "tag", f"{FILAMENT_REPO}@{DIGEST}", "alpha")])

    def test_interrupted_workshop_promotion_can_only_resume_at_the_same_digests(self) -> None:
        refs = ghcr.references(ALPHA, WORKSHOP)
        (self.dist / "digests.json").write_text(json.dumps(dict.fromkeys(refs, DIGEST)))
        aliases: dict[str, str] = {}

        def tag(*args: str) -> None:
            self.assertEqual(args[:2], ("oras", "tag"))
            if len(aliases) == 1 and interrupted:
                raise ToolError("lost connection")
            repository, value = args[2].split("@")
            aliases[repository] = value

        with (
            patch.object(ghcr, "write", side_effect=tag),
            patch.object(ghcr, "resolve", return_value=DIGEST),
            patch.object(ghcr, "read", return_value=ALPHA),
        ):
            interrupted = True
            with self.assertRaises(ToolError):
                ghcr.promote(ALPHA, self.dist, WORKSHOP)
            self.assertEqual(len(aliases), 1)
            interrupted = False
            ghcr.promote(ALPHA, self.dist, WORKSHOP)
        self.assertEqual(aliases, {repo: DIGEST for repo in IMAGE_REPOS if repo != FILAMENT_REPO})

    def test_the_newest_release_moves_alpha_on_every_image_by_digest(self) -> None:
        self.promote(f"alpha\n{ALPHA}\n2026.12.0-alpha.8\n0.1.0-alpha.1")
        self.assertEqual(self.writes, [("oras", "tag", f"{repo}@{DIGEST}", "alpha") for repo in IMAGE_REPOS])

    def test_write_commands_fail_closed_without_the_opt_in_or_in_another_repository(self) -> None:
        context = {"GITHUB_REF": TAG, "GITHUB_SHA": SHA}
        cases = [
            (context, Reason.PUBLISHING_DISABLED),
            ({**context, "GHCR_PUBLISH": "true", "GITHUB_REPOSITORY": "someone/prism3d"}, Reason.WRONG_REPOSITORY),
        ]
        with self.record_writes():
            for operation in ("assemble", "promote"):
                for env, reason in cases:
                    with self.subTest(operation=operation, reason=reason), self.refusal() as refused:
                        ghcr.release(operation, str(self.dist), env)
                    self.assertEqual(refused.exception.reason, reason)
                with patch.dict(os.environ, context, clear=True), contextlib.redirect_stderr(io.StringIO()):
                    self.assertEqual(ghcr.main([operation, str(self.dist)]), 1)
        self.assertEqual(self.writes, [])

    def test_a_step_run_outside_github_actions_stops(self) -> None:
        with self.refusal() as refused:
            ghcr.release("plan", None, {})
        self.assertEqual(refused.exception.reason, Reason.MISSING_CONTEXT)


if __name__ == "__main__":
    unittest.main()
