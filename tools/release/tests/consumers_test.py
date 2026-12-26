"""Run the operator and guide consumers against the same release and package evidence."""

import io
import tarfile
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools import process
from tools.release import history, manifest, products, site, updates
from tools.release.manifest import LEGACY, EvidenceError, encoded, sha256
from tools.release.tests.manifest_test import DAY, FILAMENT, FIRST, SECOND, PublishedFixture, build


def archive(member: str, content: str) -> bytes:
    data = io.BytesIO()
    with tarfile.open(fileobj=data, mode="w:gz") as bundle:
        entry = tarfile.TarInfo(member)
        entry.size = len(content.encode())
        bundle.addfile(entry, io.BytesIO(content.encode()))
    return data.getvalue()


class Consumers(PublishedFixture):
    def setUp(self) -> None:
        super().setUp()
        self.fixture = manifest.document((process.ROOT / "site/__tests__/fixtures/guides.json").read_text())
        self.guides = self.fixture["guides"]
        self.archives: dict[str, bytes] = {}
        self.instructions: dict[str, str] = {}
        first = build(self.guides["workshop"]["version"], "a" * 40)
        second = build(self.guides["filament"]["version"], "b" * 40, FILAMENT)
        self.beta_update = second
        for unit, guide in self.guides.items():
            source = first if unit == "workshop" else second
            name = products.compose_archive(products.CHARTS[unit], guide["version"])
            self.archives[name] = archive(guide["file"], guide["compose"])
            source.downloads[name] = sha256(self.archives[name])
            key = f"{source.sha}:site/install/{unit}/instructions.json"
            self.instructions[key] = encoded({k: guide[k] for k in ("requirements", "start", "open", "helm")})
        self.initial = {**manifest.release(first, DAY, {}), "channel": "beta"}
        self.latest = {**manifest.release(second, DAY, self.initial), "channel": "beta"}
        self.items = [self.published(second, self.latest), self.published(first, self.initial)]
        self.enterContext(patch.object(history, "releases", return_value=self.items))
        self.enterContext(patch.object(process, "run", side_effect=self.fetch))

    def fetch(self, command: list[str | Path]) -> None:
        self.assertEqual(command[:3], ["gh", "release", "download"])
        name = str(command[command.index("-p") + 1])
        self.assertIn(str(command[3])[1:], name)
        Path(command[-1]).write_bytes(self.archives[name])

    def download(self, command: list[str]) -> str:
        if command[:2] == ["git", "show"]:
            return self.instructions[command[2]]
        return super().download(command)

    def test_only_the_changed_installation_gets_an_update_and_astro_receives_the_original_files(self) -> None:
        old = self.guides["workshop"]["version"]
        self.assertIsNone(updates.check("workshop", old, "beta"))
        self.assertEqual(
            updates.check("filament", old, "beta"),
            updates.Notice(
                "filament",
                old,
                self.guides["filament"]["version"],
                f"{products.SOURCE}/releases/tag/{self.latest['tag']}",
                manifest.ALPHA_UPGRADE,
            ),
        )
        with TemporaryDirectory() as directory:
            path = Path(directory) / "guides.json"
            self.assertEqual(site.main(["--github", self.latest["tag"], self.latest["sha"], str(path)]), 0)
            self.assertEqual(manifest.document(path.read_text()), self.fixture)

    def test_alpha_wrong_source_and_stale_retry_cannot_supply_public_guides(self) -> None:
        for tag, sha in (
            (f"v{FIRST}", self.latest["sha"]),
            (self.initial["tag"], self.initial["sha"]),
            (self.latest["tag"], "f" * 40),
        ):
            with self.subTest(tag=tag), self.assertRaises(EvidenceError):
                site.prepare(tag, sha)

    def test_corrupt_archive_wrong_product_or_missing_instruction_refuses_staging_then_recovers(self) -> None:
        tag, sha = self.latest["tag"], self.latest["sha"]
        name = next(iter(self.archives))
        key = next(iter(self.instructions))
        with patch.dict(self.archives, {name: b"corrupt"}), self.assertRaises(EvidenceError):
            site.prepare(tag, sha)
        for instructions in ("{}", encoded(self.guides["filament"])):
            with patch.dict(self.instructions, {key: instructions}), self.assertRaises(EvidenceError):
                site.prepare(tag, sha)
        self.assertEqual(site.prepare(tag, sha), self.fixture)

    def test_manifest_cannot_swap_or_invent_a_product_even_with_a_matching_github_digest(self) -> None:
        for unit in ("workshop", "printers"):
            replacement = {**self.latest["products"], unit: self.latest["products"]["filament"]}
            changed = {**self.latest, "products": replacement}
            self.items[0] = self.published(self.beta_update, changed)
            with self.subTest(unit=unit), self.assertRaises(EvidenceError):
                site.prepare(self.latest["tag"], self.latest["sha"])


class UpdateSelection(PublishedFixture):
    def test_legacy_adoption_skipped_versions_and_unchanged_entries_use_the_product_tag(self) -> None:
        items = [self.published(self.update, self.second), self.published(self.original, self.first)]
        with patch.object(history, "releases", return_value=items):
            self.assertIsNone(updates.check("workshop", FIRST, "alpha"))
            self.assertIsNone(updates.check("filament", SECOND, "alpha"))
            self.assertIsNone(updates.check("filament", "2027.1.0-alpha.1", "alpha"))
            notice = updates.check("workshop", LEGACY, "alpha")
            self.assertEqual(
                notice,
                updates.Notice(
                    "workshop", LEGACY, FIRST, f"{products.SOURCE}/releases/tag/v{FIRST}", manifest.ALPHA_UPGRADE
                ),
            )
            self.assertIsNone(updates.compare(self.second, "filament", LEGACY, "beta"))
            self.assertIsNone(updates.compare(self.second, "projects", LEGACY, "alpha"))

    def test_channel_mismatch_fails_before_network_and_offline_does_not_claim_up_to_date(self) -> None:
        items = [self.published(self.original, self.first)]
        with patch.object(history, "releases", side_effect=[process.ToolError("offline"), items]) as client:
            with self.assertRaises(EvidenceError):
                updates.check("workshop", FIRST, "stable")
            client.assert_not_called()
            with self.assertRaises(EvidenceError):
                updates.check("workshop", LEGACY, "alpha")
            self.assertIsNotNone(updates.check("workshop", LEGACY, "alpha"))
            self.assertEqual(client.call_count, 2)

    def test_incomplete_compatibility_is_not_a_prompt(self) -> None:
        for key in manifest.ALPHA_UPGRADE:
            policy = {**manifest.ALPHA_UPGRADE, key: None}
            with self.subTest(key=key), self.assertRaises(EvidenceError):
                updates.requirements(policy)
