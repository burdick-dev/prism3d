"""Check the immutable release assets and the per-product history used by the next dry run."""

import unittest
from typing import Any
from unittest.mock import patch

from tools import process
from tools.release import history, manifest, products
from tools.release.manifest import LEGACY, Evidence, EvidenceError, encoded, sha256

FIRST = "2026.12.0-alpha.1"
SECOND = "2026.12.0-alpha.2"
DAY = "2026-12-26"
FILAMENT = frozenset({"filament"})


def build(version: str, sha: str, units: frozenset[str] = products.ALL) -> Evidence:
    downloads = {name: sha256(name.encode()) for name in products.archives(version, units)}
    oci = {ref: sha256(ref.encode()) for ref in products.references(version, units)}
    return Evidence(version, sha, units, downloads, oci)


class PublishedFixture(unittest.TestCase):
    def setUp(self) -> None:
        self.enterContext(patch.object(process, "run", side_effect=AssertionError("unexpected command")))
        self.data: dict[tuple[str, str], str] = {}
        self.shas: dict[str, str] = {}
        self.enterContext(patch.object(history, "source", side_effect=self.shas.__getitem__))
        self.enterContext(patch.object(process, "output", side_effect=self.download))
        self.original = build(FIRST, "a" * 40)
        self.first = manifest.release(self.original, DAY, {})
        self.update = build(SECOND, "b" * 40, FILAMENT)
        self.second = manifest.release(self.update, DAY, self.first)

    def download(self, command: list[str]) -> str:
        self.assertEqual(command[:3], ["gh", "release", "download"])
        return self.data[command[3], command[command.index("-p") + 1]]

    def published(self, evidence: Evidence, record: dict[str, Any] | None = None) -> dict[str, Any]:
        tag = f"v{evidence.version}"
        self.shas[evidence.version] = evidence.sha
        assets = dict(evidence.downloads)
        self.data[tag, "digests.json"] = encoded(evidence.oci)
        if record is not None:
            self.data[tag, "release.json"] = encoded(record)
        for (release, name), data in self.data.items():
            if release == tag:
                assets[name] = sha256(data.encode())
        sums = "".join(f"{digest[7:]}  {name}\n" for name, digest in evidence.downloads.items())
        assets["SHA256SUMS"] = sha256(sums.encode())
        return {
            "tag_name": tag,
            "immutable": True,
            "prerelease": True,
            "published_at": f"{DAY}T00:00:00Z",
            "assets": [{"name": name, "digest": digest, "state": "uploaded"} for name, digest in assets.items()],
        }


class History(PublishedFixture):
    def test_transfer_preserves_the_verified_baseline_but_not_the_old_destinations(self) -> None:
        item = self.published(self.original, self.first)
        for entry in item["assets"]:
            key = item["tag_name"], entry["name"]
            if key in self.data:
                self.data[key] = self.data[key].replace(products.OWNER, "burdick-dev")
                entry["digest"] = sha256(self.data[key].encode())
        baseline = history.baseline([item], "alpha")
        self.assertEqual(baseline, {**self.first, "published_at": item["published_at"]})
        self.assertEqual(manifest.release(self.update, DAY, baseline), self.second)

        later = self.published(self.update, self.second)
        key = later["tag_name"], "digests.json"
        self.data[key] = self.data[key].replace(products.OWNER, "burdick-dev")
        asset = next(entry for entry in later["assets"] if entry["name"] == key[1])
        asset["digest"] = sha256(self.data[key].encode())
        with self.assertRaises(EvidenceError):
            history.baseline([item, later], "alpha")

    def test_first_adoption_reads_only_real_packages_without_inventing_an_upgrade_path(self) -> None:
        original = build(LEGACY, "c" * 40)
        baseline = history.baseline([self.published(original)], "alpha")
        self.assertEqual(baseline["sha"], original.sha)
        self.assertEqual(baseline["products"]["projects"], {"status": "unavailable"})
        self.assertEqual(baseline["products"]["printers"], {"status": "unavailable"})
        self.assertNotIn("upgrade", baseline["products"]["filament"])
        with self.assertRaises(EvidenceError):
            manifest.release(self.update, DAY, baseline)
        self.assertEqual(manifest.release(self.original, DAY, baseline), self.first)

    def test_partial_release_keeps_original_downloads_sources_and_digests(self) -> None:
        prior = self.published(self.original, self.first)
        latest = self.published(self.update, self.second)
        latest["published_at"] = "2026-12-27T00:01:00Z"
        self.assertEqual(
            history.baseline([prior, latest], "alpha"), {**self.second, "published_at": latest["published_at"]}
        )
        unchanged = self.second["products"]["workshop"]
        self.assertEqual(unchanged, {**self.first["products"]["workshop"], "status": "unchanged"})
        self.assertEqual(unchanged["sha"], self.original.sha)
        self.assertEqual(len(unchanged["oci"]), 4)
        self.assertEqual(self.second["support"]["postgres"]["version"], FIRST)
        filament = self.second["products"]["filament"]
        self.assertEqual(filament["version"], SECOND)
        self.assertTrue(filament["upgrade"]["backup_required"])
        self.assertEqual(filament["upgrade"]["supported_from"], [])
        for name, download in filament["downloads"].items():
            self.assertEqual(download["url"], f"{products.SOURCE}/releases/download/v{SECOND}/{name}")
            self.assertEqual(download["digest"], self.update.downloads[name])

    def test_missing_evidence_cannot_be_treated_as_the_first_release(self) -> None:
        latest = self.published(self.update, self.second)
        for items in ([], [latest], [{**latest, "immutable": False}], [{**latest, "assets": latest["assets"][1:]}]):
            with self.subTest(items=items), self.assertRaises(EvidenceError):
                history.baseline(items, "alpha")

    def test_github_asset_digests_and_published_checksums_must_agree(self) -> None:
        item = self.published(self.original, self.first)
        for entry in item["assets"]:
            with (
                self.subTest(name=entry["name"]),
                patch.dict(entry, digest=sha256(b"changed")),
                self.assertRaises(EvidenceError),
            ):
                history.baseline([item], "alpha")

    def test_an_invalid_matrix_or_forged_carry_forward_is_not_a_baseline(self) -> None:
        prior = self.published(self.original, self.first)
        changes: list[dict[str, Any]] = [
            {"schema": 2},
            {"channel": "beta"},
            {"sha": "d" * 40},
            {"products": self.first["products"]},
            {"support": {}},
            {"verified_on": "not a date"},
            {"verified_on": "2027-01-01"},
        ]
        for changed in changes:
            latest = self.published(self.update, {**self.second, **changed})
            with self.subTest(changed=changed), self.assertRaises(EvidenceError):
                history.baseline([latest, prior], "alpha")

    def test_a_draft_does_not_advance_the_baseline_or_seed_another_channel(self) -> None:
        prior = self.published(self.original, self.first)
        draft = self.published(self.update, self.second)
        pages = [[{**draft, "draft": True}], [{**prior, "draft": False}]]
        with patch.object(process, "output", return_value=encoded(pages)):
            items = history.releases()
        self.assertEqual(history.baseline(items, "alpha"), {**self.first, "published_at": prior["published_at"]})
        self.assertEqual(history.baseline(items, "beta"), {})
