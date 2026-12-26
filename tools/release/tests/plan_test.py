"""The plan is reviewed before tagging and independently recomputed on every release runner."""

import contextlib
import io
import json
import os
import subprocess
import unittest
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from tools import process
from tools.release import announce, ghcr, history, manifest, package_alpha, plan, products
from tools.release.manifest import EvidenceError, encoded
from tools.release.tests.manifest_test import DAY, FILAMENT, FIRST, SECOND, build

HEAD = "f" * 40
BASE = "a" * 40
REQUEST = plan.Request("2026.12", "alpha", None, [], {}, "")
PREVIOUS = manifest.release(build(FIRST, BASE), DAY, {})
TAGS = [f"v{FIRST}"]
STANDALONE = {"filament": ["Compose now preserves spool settings."]}
SHARED = {"workshop": ["Spool totals include refills."], "filament": ["Refills count toward spool totals."]}


class Planning(unittest.TestCase):
    def setUp(self) -> None:
        self.enterContext(patch.object(process, "run", side_effect=AssertionError("Unexpected external command")))

    def proposal(self, paths: list[str], request: plan.Request = REQUEST) -> plan.Plan:
        return plan.generate(request, HEAD, TAGS, PREVIOUS, {}, lambda *_: paths)

    def test_each_unit_gets_its_own_comparison_even_after_a_skipped_release(self) -> None:
        previous = manifest.release(build(SECOND, "b" * 40, FILAMENT), DAY, PREVIOUS)
        paths = {BASE: ["apps/filament/service/src/lib.rs", "compose.filament.yaml"], "b" * 40: ["site/page.md"]}
        diff = Mock(side_effect=lambda base, _sha: paths[base])
        result = plan.generate(REQUEST, HEAD, [*TAGS, f"v{SECOND}"], previous, {}, diff)
        self.assertEqual(diff.call_count, 2)
        self.assertEqual(result.units, {"workshop"})
        self.assertEqual(result.review["from"]["filament"]["sha"], "b" * 40)
        self.assertEqual(result.review["from"]["workshop"]["sha"], BASE)
        self.assertEqual(result.review["reasons"]["workshop"], ["apps/filament/service/src/lib.rs"])

    def test_only_affected_installations_get_artifacts(self) -> None:
        for path, expected in (
            ("apps/filament/help/spools.md", products.APPLICATIONS),
            ("compose.filament.yaml", FILAMENT),
            ("deploy/charts/postgres/values.yaml", products.ALL),
            ("apps/production/web/src/control.ts", frozenset({"workshop"})),
            ("site/src/release-notes.json", frozenset()),
            ("tools/release/tests/plan_test.py", frozenset()),
        ):
            with self.subTest(path=path):
                result = self.proposal([path])
                self.assertEqual(result.units, expected)
                self.assertCountEqual(result.review["downloads"], products.archives(SECOND, expected))
                self.assertCountEqual(result.review["oci"], products.references(SECOND, expected))

    def test_review_can_add_a_product_or_record_an_exclusion_but_not_drop_a_shared_chart_consumer(self) -> None:
        self.assertEqual(self.proposal([], replace(REQUEST, include=["filament"])).units, FILAMENT)
        exclusion = replace(REQUEST, exclude={"workshop": "reviewed standalone change to shared generator"})
        result = self.proposal(["tools/release/package_alpha.py"], exclusion)
        self.assertEqual(result.units, FILAMENT)
        self.assertEqual(result.review["request"]["exclude"], exclusion.exclude)
        with self.assertRaises(EvidenceError):
            replace(REQUEST, exclude={"workshop": "  "})
        with self.assertRaises(EvidenceError):
            self.proposal(["deploy/charts/postgres/values.yaml"], exclusion)

    def test_git_diff_preserves_both_sides_of_renames_and_rejects_missing_history(self) -> None:
        with (
            patch.object(process, "run", return_value=subprocess.CompletedProcess([], 0)),
            patch.object(process, "output", return_value="compose.filament.yaml\0docs/old file.md\0") as diff,
        ):
            paths = plan.changed(BASE, HEAD)
        self.assertIn("--no-renames", diff.call_args.args[0])
        self.assertEqual(self.proposal(paths).units, FILAMENT)
        with (
            patch.object(process, "run", return_value=subprocess.CompletedProcess([], 1)),
            self.assertRaises(EvidenceError),
        ):
            plan.changed(BASE, HEAD)

    def test_approval_is_bound_to_the_exact_commit_tag_history_and_selection(self) -> None:
        proposed = self.proposal(["compose.filament.yaml"], replace(REQUEST, notes=STANDALONE))
        changed_notes = {**proposed.review["request"], "notes": {"filament": ["Different feature."]}}
        for changed in (
            {"sha": BASE},
            {"tag": "v" + FIRST},
            {"baseline": "old"},
            {"selected": ["workshop"]},
            {"request": changed_notes},
        ):
            with (
                self.subTest(changed=changed),
                patch.object(plan, "annotation", return_value={**proposed.review, **changed}),
                patch.object(plan, "candidate", return_value=proposed),
                self.assertRaises(EvidenceError),
            ):
                plan.approved(SECOND, HEAD)

    def test_unknown_input_requires_an_explicit_review_and_no_op_cannot_publish(self) -> None:
        for paths in ([], ["new/input"]):
            proposal = self.proposal(paths)
            with (
                patch.object(plan, "annotation", return_value=proposal.review),
                patch.object(plan, "candidate", return_value=proposal),
                self.assertRaises(EvidenceError),
            ):
                plan.approved(SECOND, HEAD)
        reviewed = self.proposal(
            ["new/input"], replace(REQUEST, review_unknown="ship all units conservatively", notes=SHARED)
        )
        with (
            patch.object(plan, "annotation", return_value=reviewed.review),
            patch.object(plan, "candidate", return_value=reviewed),
        ):
            self.assertEqual(plan.approved(SECOND, HEAD).units, products.ALL)

    def test_dry_run_without_notes_is_not_approval_even_with_a_valid_selection(self) -> None:
        proposal = self.proposal(["compose.filament.yaml"])
        self.assertIsNone(proposal.review["request"]["notes"])
        with (
            patch.object(plan, "annotation", return_value=proposal.review),
            patch.object(plan, "candidate", return_value=proposal),
            self.assertRaises(EvidenceError),
        ):
            plan.approved(SECOND, HEAD)

    def test_notes_must_cover_exactly_the_selected_applications(self) -> None:
        for paths, changes in (
            (["apps/filament/help/spools.md"], STANDALONE),
            (["compose.filament.yaml"], SHARED),
            (["compose.filament.yaml"], {**STANDALONE, "printers": ["Unavailable."]}),
            (["deploy/charts/postgres/values.yaml"], {**SHARED, "postgres": ["Not an application."]}),
            ([], STANDALONE),
        ):
            with self.subTest(paths=paths, changes=changes), self.assertRaises(EvidenceError):
                self.proposal(paths, replace(REQUEST, notes=changes))

    def test_malformed_or_ambiguous_local_notes_stop_planning(self) -> None:
        path = Path(self.enterContext(TemporaryDirectory())) / "notes.json"
        for data in (None, b"\xff", b"{", b"[]", b'{"filament":["One"],"filament":["Two"]}'):
            if data is not None:
                path.write_bytes(data)
            with self.subTest(data=data), contextlib.redirect_stderr(io.StringIO()):
                self.assertEqual(plan.main(["--github", "--notes", str(path)]), 1)

    def test_no_non_alpha_channel_can_reach_this_publisher(self) -> None:
        for channel in ("dev", "beta", "rc", "stable"):
            proposal = self.proposal(["compose.yaml"], replace(REQUEST, channel=channel))
            with (
                self.subTest(channel=channel),
                patch.object(plan, "annotation", return_value=proposal.review),
                self.assertRaises(EvidenceError),
            ):
                plan.approved(SECOND, HEAD)

    def test_real_dry_run_json_round_trips_through_the_pushed_tag_without_reallocating(self) -> None:
        tag = f"v{SECOND}"
        responses = {
            ("git", "status", "--porcelain"): "",
            ("git", "rev-parse", "HEAD"): HEAD,
            ("git", "tag", "--list", "v*"): "\n".join(TAGS),
            ("git", "diff", "--no-renames", "--name-only", "-z", BASE, HEAD, "--"): "compose.filament.yaml\0",
        }
        output = io.StringIO()
        with (
            patch.object(process, "output", side_effect=lambda command: responses[tuple(command)]),
            patch.object(process, "run", return_value=subprocess.CompletedProcess([], 0)) as runner,
            patch.object(history, "releases", return_value=[]),
            patch.object(history, "baseline", return_value=PREVIOUS),
            contextlib.redirect_stdout(output),
        ):
            args = ["--github", "--month", "2026.12"]
            with contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(plan.main(args), 0)
            with TemporaryDirectory() as root:
                path = Path(root) / "changes.json"
                path.write_text(encoded(STANDALONE))
                self.assertEqual(plan.main([*args, "--notes", str(path), "--json"]), 0)
            review = json.loads(output.getvalue())
            self.assertEqual(review["tag"], tag)
            self.assertEqual(review["request"]["notes"], STANDALONE)
            responses["git", "tag", "--list", "v*"] += "\n" + tag
            responses["git", "for-each-ref", "--format=%(contents)", f"refs/tags/{tag}"] = encoded(review)
            self.assertEqual(plan.approved(SECOND, HEAD).units, FILAMENT)
            responses["git", "tag", "--list", "v*"] += "\nv2026.12.0-alpha.3"
            with self.assertRaises(EvidenceError):
                plan.approved(SECOND, HEAD)
        for call in runner.call_args_list:
            self.assertEqual(call.args[0][:3], ["git", "merge-base", "--is-ancestor"])


class ReviewedPipeline(unittest.TestCase):
    def setUp(self) -> None:
        self.enterContext(patch.object(process, "run", side_effect=AssertionError("Unexpected external command")))
        self.root = Path(self.enterContext(TemporaryDirectory()))
        request = replace(REQUEST, notes=STANDALONE)
        self.plan = plan.generate(request, HEAD, TAGS, PREVIOUS, {}, lambda *_: ["compose.filament.yaml"])
        self.evidence = build(SECOND, HEAD, FILAMENT)
        for name in self.evidence.downloads:
            (self.root / name).write_text(name)
        self.sums = self.root / "SHA256SUMS"
        self.sums.write_text("".join(f"{digest[7:]}  {name}\n" for name, digest in self.evidence.downloads.items()))
        (self.root / "digests.json").write_text(encoded(self.evidence.oci))
        self.record = self.root / "release.json"
        aliases = {
            f"{image.repository}:alpha": PREVIOUS["products"]["workshop"]["oci"][image.reference(FIRST)]
            for image in products.images(frozenset({"workshop"}))
        }
        self.enterContext(patch.object(ghcr, "resolve", side_effect=aliases.__getitem__))

    def stage(self, operation: str) -> None:
        ghcr.execute(operation, str(self.root), SECOND, HEAD, self.plan)

    def test_reviewed_scope_drives_downloads_both_native_builds_and_assembly(self) -> None:
        with patch.object(package_alpha, "package") as package:
            self.stage("plan")
            package.assert_called_once_with(SECOND, str(self.root), units=FILAMENT)
        for arch in ghcr.ARCHES:
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                ghcr.execute("bake", arch, SECOND, HEAD, self.plan)
            self.assertEqual(list(json.loads(output.getvalue())["target"]), ["filament"])
        with patch.object(ghcr, "assemble") as assemble:
            self.stage("assemble")
            assemble.assert_called_once_with(SECOND, HEAD, self.root, FILAMENT)

    def test_no_verified_record_on_a_failed_public_check_then_a_retry_promotes_only_the_selected_unit(self) -> None:
        with (
            patch.object(ghcr, "verify", side_effect=process.ToolError("private")),
            self.assertRaises(process.ToolError),
        ):
            self.stage("verify")
        self.assertFalse(self.record.exists())
        with patch.object(ghcr, "verify", return_value=[]) as verify:
            self.stage("verify")
            verify.assert_called_once_with(SECOND, self.root, FILAMENT)
        record = manifest.document(self.record.read_text())
        self.assertEqual(record["products"]["filament"]["sha"], HEAD)
        self.assertEqual(record["products"]["workshop"]["sha"], BASE)
        with patch.object(ghcr, "promote") as promote, patch.object(announce, "publish") as publish:
            self.stage("promote")
            self.stage("announce")
            promote.assert_called_once_with(SECOND, self.root, FILAMENT)
            publish.assert_called_once_with(self.plan, self.root, self.evidence.downloads, record)

    def test_substituted_download_or_guidance_cannot_reach_the_announcement(self) -> None:
        record = manifest.release(self.evidence, DAY, PREVIOUS)
        product = record["products"]["filament"]
        for change in ({"downloads": {"url": "https://example.invalid"}}, {"upgrade": None}, {"status": "unchanged"}):
            with self.subTest(change=change), patch.dict(product, change), self.assertRaises(ghcr.ReleaseError):
                self.record.write_text(encoded(record))
                self.stage("announce")

    def test_manifest_with_duplicate_keys_is_not_the_verified_artifact(self) -> None:
        record = manifest.release(self.evidence, DAY, PREVIOUS)
        self.record.write_text('{"products": {},' + encoded(record)[1:])
        with patch.object(announce, "publish") as publish, self.assertRaises(EvidenceError):
            self.stage("announce")
        publish.assert_not_called()

    def test_a_failed_prior_promotion_cannot_be_carried_forward_as_unchanged(self) -> None:
        self.record.write_text(encoded(manifest.release(self.evidence, DAY, PREVIOUS)))
        for operation in ("assemble", "promote"):
            with (
                self.subTest(operation=operation),
                patch.object(ghcr, "resolve", return_value=manifest.sha256(b"orphan")),
                self.assertRaises(ghcr.ReleaseError) as failure,
            ):
                self.stage(operation)
            self.assertEqual(failure.exception.reason, ghcr.Reason.ALIAS_DRIFT)

    def test_replaced_evidence_blocks_aliases_and_the_announcement(self) -> None:
        self.record.write_text(encoded(manifest.release(self.evidence, DAY, PREVIOUS)))
        (self.root / "digests.json").write_text(encoded(dict.fromkeys(self.evidence.oci, manifest.sha256(b"changed"))))
        for operation in ("promote", "announce"):
            with self.subTest(operation=operation), self.assertRaises(ghcr.ReleaseError):
                self.stage(operation)

    def test_missing_extra_or_altered_archives_stop_before_upload(self) -> None:
        first = self.root / next(iter(self.evidence.downloads))
        with patch.object(ghcr, "assemble") as assemble:
            first.write_bytes(b"changed")
            with self.assertRaises(EvidenceError):
                self.stage("assemble")
            first.unlink()
            with self.assertRaises(EvidenceError):
                self.stage("assemble")
            first.write_text(first.name)
            (self.root / "unexpected.tgz").write_bytes(b"extra")
            with self.assertRaises(EvidenceError):
                self.stage("assemble")
            assemble.assert_not_called()

    def test_every_runner_checks_approval_before_touching_anything(self) -> None:
        event = self.root / "event.json"
        event.write_text(encoded({"created": True, "deleted": False}))
        env = {
            "GITHUB_REPOSITORY": products.REPOSITORY,
            "GHCR_PUBLISH": "true",
            "GITHUB_REF": f"refs/tags/v{SECOND}",
            "GITHUB_SHA": HEAD,
            "GITHUB_EVENT_PATH": str(event),
            "GITHUB_EVENT_NAME": "push",
            "GITHUB_REF_TYPE": "tag",
            "GITHUB_REF_PROTECTED": "true",
        }
        with (
            patch.object(ghcr, "plan", return_value=SECOND),
            patch.object(plan, "approved", side_effect=EvidenceError("stale plan")),
            patch.object(ghcr, "execute") as execute,
            patch.dict(os.environ, env, clear=True),
            contextlib.redirect_stderr(io.StringIO()),
        ):
            for operation in ("plan", "bake", "assemble", "verify", "promote", "announce"):
                with self.subTest(operation=operation):
                    self.assertEqual(ghcr.main([operation, "amd64" if operation == "bake" else str(self.root)]), 1)
            execute.assert_not_called()
