"""Exercise announcement, interrupted uploads and lost responses without GitHub writes."""

import unittest
from dataclasses import replace
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any
from unittest.mock import patch

from tools import process
from tools.release import announce, history, manifest, notes, plan, products
from tools.release.manifest import EvidenceError, encoded, sha256
from tools.release.tests.manifest_test import DAY, FILAMENT, SECOND, build
from tools.release.tests.plan_test import HEAD, PREVIOUS, REQUEST, STANDALONE, TAGS

TAG = f"v{SECOND}"


class Announcement(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = Path(self.enterContext(TemporaryDirectory()))
        request = replace(REQUEST, notes=STANDALONE)
        self.approved = plan.generate(request, HEAD, TAGS, PREVIOUS, {}, lambda *_: ["compose.filament.yaml"])
        self.evidence = build(SECOND, HEAD, FILAMENT)
        self.record = manifest.release(self.evidence, DAY, PREVIOUS)
        (self.directory / "release.json").write_text(encoded(self.record))
        for name in [*self.evidence.downloads, "digests.json", "SHA256SUMS"]:
            (self.directory / name).write_text(name)
        self.items: list[dict[str, Any]] = []
        self.commands: list[list[str | Path]] = []
        self.enterContext(patch.object(process, "run", side_effect=self.run_gh))
        self.enterContext(patch.object(history, "releases", return_value=self.items))

    def run_gh(self, args: list[str | Path]) -> None:
        self.assertEqual(args[:2], ["gh", "release"])
        self.assertEqual(args[3:6], [TAG, "--repo", products.REPOSITORY])
        self.commands.append(args)
        if args[2] == "upload":
            for path in args[6:]:
                self.assertIsInstance(path, Path)
                asset = {"name": Path(path).name, "state": "uploaded", "digest": sha256(Path(path).read_bytes())}
                self.items[0]["assets"].append(asset)
            return
        for flag in ("--verify-tag", "--prerelease", "--latest=false"):
            self.assertIn(flag, args)
        if args[2] == "create":
            self.assertIn("--draft", args)
            self.assertNotIn("--generate-notes", args)
            self.assertNotIn("--notes-from-tag", args)
            self.items.append(
                {
                    "id": 1,
                    "name": args[args.index("--title") + 1],
                    "body": args[args.index("--notes") + 1],
                    "author": {"login": "github-actions[bot]"},
                    "tag_name": TAG,
                    "draft": True,
                    "prerelease": True,
                    "assets": [],
                }
            )
        else:
            self.assertEqual(args[2], "edit")
            self.assertIn("--draft=false", args)
            self.assertEqual(args[args.index("--notes") + 1], self.items[0]["body"])
            self.assertEqual(args[args.index("--tag") + 1], TAG)
            self.items[0].update(draft=False, immutable=True)

    def publish(self) -> None:
        announce.publish(self.approved, self.directory, self.evidence.downloads, self.record)

    def test_checks_guide_at_tag_and_all_assets_then_accepts_an_already_completed_retry(self) -> None:
        self.publish()
        self.publish()
        self.assertEqual([args[2] for args in self.commands], ["create", "upload", "edit"])
        item = self.items[0]
        self.assertEqual(item["body"], notes.render(self.approved, self.record))
        self.assertCountEqual(
            [asset["name"] for asset in item["assets"]],
            [*self.evidence.downloads, "release.json", "digests.json", "SHA256SUMS"],
        )

    def test_unreviewed_or_appended_notes_cannot_publish_on_creation_or_retry(self) -> None:
        with patch.dict(self.approved.review["request"], notes=None), self.assertRaises(EvidenceError):
            self.publish()
        self.assertEqual(self.commands, [])
        self.publish()
        self.commands.clear()
        item = self.items[0]
        for draft in (True, False):
            with patch.dict(item, draft=draft, body=item["body"] + "\nExtra text."), self.assertRaises(EvidenceError):
                self.publish()
        self.assertEqual(self.commands, [])

    def test_body_changed_during_upload_stops_publication(self) -> None:
        def tamper(args: list[str | Path]) -> None:
            self.run_gh(args)
            if args[2] == "upload":
                self.items[0]["body"] = "New and unreviewed."

        with patch.object(process, "run", side_effect=tamper), self.assertRaises(EvidenceError):
            self.publish()
        self.assertEqual([args[2] for args in self.commands], ["create", "upload"])
        self.assertTrue(self.items[0]["draft"])

    def test_partial_draft_only_uploads_missing_assets(self) -> None:
        self.publish()
        self.items[0].update(draft=True, immutable=False)
        missing = self.items[0]["assets"].pop()
        self.commands.clear()
        self.publish()
        self.assertEqual([args[2] for args in self.commands], ["upload", "edit"])
        self.assertEqual(self.commands[0][6:], [self.directory / missing["name"]])

    def test_foreign_draft_or_mismatched_asset_never_gets_published_or_overwritten(self) -> None:
        self.publish()
        item = self.items[0]
        self.commands.clear()
        with patch.dict(item, draft=True, author={"login": "other"}), self.assertRaises(EvidenceError):
            self.publish()
        item["assets"][0]["digest"] = sha256(b"unexpected")
        for draft in (True, False):
            with patch.dict(item, draft=draft), self.assertRaises(EvidenceError):
                self.publish()
        self.assertEqual(self.commands, [])
