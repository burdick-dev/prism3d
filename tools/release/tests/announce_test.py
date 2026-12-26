"""Exercise announcement, interrupted uploads and lost responses without GitHub writes."""

import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any
from unittest.mock import patch

from tools import process
from tools.release import announce, history, products
from tools.release.manifest import EvidenceError, sha256

TAG = "v2026.12.0-alpha.1"


class Announcement(unittest.TestCase):
    def setUp(self) -> None:
        self.directory = Path(self.enterContext(TemporaryDirectory()))
        self.files = products.archives(TAG[1:], frozenset({"filament"}))
        self.downloads = {name: sha256(name.encode()) for name in self.files}
        for name in [*self.files, "release.json", "digests.json", "SHA256SUMS"]:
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
            self.assertEqual(args[args.index("--tag") + 1], TAG)
            self.items[0].update(draft=False, immutable=True)

    def publish(self) -> None:
        announce.publish(TAG, self.directory, self.downloads)

    def test_checks_guide_at_tag_and_all_assets_then_accepts_an_already_completed_retry(self) -> None:
        self.publish()
        self.publish()
        self.assertEqual([args[2] for args in self.commands], ["create", "upload", "edit"])
        item = self.items[0]
        guide = "deploy/alpha/README.md"
        self.assertIn(f"{products.SOURCE}/blob/{TAG}/{guide}", item["body"].split())
        self.assertTrue((process.ROOT / guide).is_file())
        self.assertCountEqual(
            [asset["name"] for asset in item["assets"]], [*self.files, "release.json", "digests.json", "SHA256SUMS"]
        )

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
