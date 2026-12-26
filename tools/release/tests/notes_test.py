"""Product scope, public Markdown and upgrade instructions for selective alpha releases."""

import base64
import re
import unittest
from dataclasses import replace
from typing import Any

from tools import process
from tools.release import manifest, notes, plan, products
from tools.release.manifest import EvidenceError
from tools.release.tests.manifest_test import DAY, FILAMENT, FIRST, SECOND, build
from tools.release.tests.plan_test import HEAD, PREVIOUS, REQUEST, SHARED, STANDALONE, TAGS


def links(markdown: str) -> dict[str, str]:
    return dict(re.findall(r"\[([^]]+)]\(([^)]+)\)", markdown))


def bullets(markdown: str) -> list[str]:
    return [line[2:] for line in markdown.splitlines() if line.startswith("- ")]


def sections(approved: plan.Plan, record: dict[str, Any]) -> dict[str, str]:
    intro, *parts = notes.render(approved, record).split("\n\n## ")
    return {"intro": intro, **{part.splitlines()[0].partition(" · ")[0]: part for part in parts}}


class CuratedChanges(unittest.TestCase):
    def test_public_changes_are_plain_sentences_not_a_second_source_of_links_or_versions(self) -> None:
        for value in (
            "",
            " ",
            "Unexpected\nheading",
            "Hidden\u202edirection",
            "Tab\there",
            "X" * 241,
            "Images <img>",
            "See https://example.org",
            "Read example.org",
            "Link [text](target)",
            "Ping @someone",
            "Merge pull request",
            "Fixes #123",
            "fix(compose): packaging",
            "Full Changelog",
            "Commit a123bcd",
            "New in v2027.1.0",
            "Alpha feature",
            "New beta",
        ):
            with self.subTest(value=value), self.assertRaises(EvidenceError):
                notes.require_changes({"filament": [value]}, FILAMENT)
        valid = {"filament": ["Spool weight shows 0.5 g.", "X" * 240]}
        self.assertEqual(notes.require_changes(valid, FILAMENT), valid)

    def test_each_product_requires_a_bounded_nonempty_json_array_of_strings(self) -> None:
        cases: list[Any] = [[], False, ["ok", 1], "Not a list", None, ["Change"] * 11]
        for value in cases:
            data = {"filament": value}
            with self.subTest(value=value), self.assertRaises(EvidenceError):
                notes.require_changes(data, FILAMENT)


class AnnouncementBody(unittest.TestCase):
    def test_host_fixture_matches_the_published_manifest_for_a_standalone_only_release(self) -> None:
        directory = process.ROOT / "host/service/tests/fixtures"
        prior = manifest.release(build(FIRST, "a" * 40), DAY, {})
        current = manifest.release(build(SECOND, "b" * 40, FILAMENT), DAY, prior)
        self.assertEqual((directory / "filament-release.json").read_bytes(), manifest.encoded(current).encode())

    def test_anonymous_release_list_contains_the_exact_verified_asset_without_another_request(self) -> None:
        proposal = plan.generate(replace(REQUEST, notes=SHARED), HEAD, TAGS, PREVIOUS, {}, lambda *_: ["Cargo.lock"])
        record = manifest.release(build(SECOND, HEAD, proposal.units), DAY, PREVIOUS)
        message = notes.render(proposal, record)
        (payload,) = re.findall(r"^<!-- prism3d-release-v1:(\S+) -->$", message, re.MULTILINE)
        self.assertEqual(base64.b64decode(payload, validate=True), manifest.encoded(record).encode())

    def test_shared_changes_show_both_products_and_one_atomic_workshop(self) -> None:
        request = replace(REQUEST, notes=SHARED)
        proposal = plan.generate(request, HEAD, TAGS, PREVIOUS, {}, lambda *_: ["apps/filament/help/spools.md"])
        record = manifest.release(build(SECOND, HEAD, proposal.units), DAY, PREVIOUS)
        body = sections(proposal, record)
        workshop = body["Prism3D Workshop"]
        filament = body["Filament by Prism3D (standalone)"]
        self.assertEqual(bullets(workshop), SHARED["workshop"])
        self.assertEqual(bullets(filament), SHARED["filament"])
        self.assertIn(notes.WORKSHOP_INSTALL, workshop.split("\n\n"))
        self.assertNotIn(notes.WORKSHOP_INSTALL, filament.split("\n\n"))
        for section in (workshop, filament):
            self.assertEqual(links(section)[SECOND], f"{products.SOURCE}/releases/tag/v{SECOND}")
            self.assertEqual(section.splitlines()[0].split(" · ")[-1], "updated")
        self.assertEqual(links(body["Unavailable"]), {})
        labels = {word.strip(".").lower() for word in body["Unavailable"].split()}
        self.assertTrue(set(manifest.UNAVAILABLE) <= labels)
        self.assertEqual(
            links(body["intro"]), {"release.json": f"{products.SOURCE}/releases/download/v{SECOND}/release.json"}
        )
        self.assertEqual(len(body), 6)

    def test_standalone_only_after_skipped_versions_keeps_the_workshop_and_chart_links(self) -> None:
        previous = manifest.release(build(SECOND, "b" * 40, FILAMENT), DAY, PREVIOUS)
        request = replace(REQUEST, notes=STANDALONE, review_unknown="Private review reason")
        tags = [*TAGS, f"v{SECOND}"]
        proposal = plan.generate(request, HEAD, tags, previous, {}, lambda *_: ["compose.filament.yaml"])
        third = "2026.12.0-alpha.3"
        record = manifest.release(build(third, HEAD, proposal.units), DAY, previous)
        body = sections(proposal, record)
        workshop = body["Prism3D Workshop"]
        postgres = body["Optional Postgres chart"]
        filament = body["Filament by Prism3D (standalone)"]
        for part in (workshop, postgres):
            self.assertEqual(part.splitlines()[0].split(" · ")[-1], "unchanged")
            self.assertEqual(bullets(part), [])
            self.assertEqual(links(part)[FIRST], f"{products.SOURCE}/releases/tag/v{FIRST}")
        self.assertEqual(bullets(filament), STANDALONE["filament"])
        guide = "deploy/alpha/README.md"
        self.assertTrue((process.ROOT / guide).is_file())
        for unit, part, version in (("workshop", workshop, FIRST), ("filament", filament, third)):
            urls = links(part)
            self.assertEqual(urls["Install and verify"], f"{products.SOURCE}/blob/v{version}/{guide}")
            downloads = record["products"][unit]["downloads"]
            self.assertCountEqual([urls["Compose"], urls["Helm"]], [item["url"] for item in downloads.values()])
        chart = products.chart_archive("prism3d-postgres", FIRST)
        self.assertEqual(links(postgres)["Helm chart"], record["support"]["postgres"]["downloads"][chart]["url"])

    def test_shared_chart_uses_current_version_without_getting_its_own_product_changes(self) -> None:
        request = replace(REQUEST, notes=SHARED)
        proposal = plan.generate(request, HEAD, TAGS, PREVIOUS, {}, lambda *_: ["deploy/charts/postgres/values.yaml"])
        record = manifest.release(build(SECOND, HEAD), DAY, PREVIOUS)
        chart = sections(proposal, record)["Optional Postgres chart"]
        self.assertEqual(chart.splitlines()[0].split(" · ")[-1], "updated")
        self.assertEqual(links(chart)[SECOND], f"{products.SOURCE}/releases/tag/v{SECOND}")
        self.assertEqual(bullets(chart), [])

    def test_fresh_install_guidance_carries_the_reviewed_steps_not_a_guessed_upgrade_path(self) -> None:
        request = replace(REQUEST, notes=STANDALONE)
        proposal = plan.generate(request, HEAD, TAGS, PREVIOUS, {}, lambda *_: ["compose.filament.yaml"])
        record = manifest.release(build(SECOND, HEAD, FILAMENT), DAY, PREVIOUS)
        steps = bullets(sections(proposal, record)["Before installing an updated product"])
        values = dict(step.split(": ", 1) for step in steps)
        policy = proposal.review["upgrade"]
        self.assertEqual(values["Migration"].strip("*."), policy["migration"])
        self.assertEqual(values["Manual steps"], policy["manual_steps"])
        self.assertEqual(values["Recovery"], policy["recovery"])
        self.assertTrue(values["Breaking changes"])
        self.assertTrue(values["Supported starting versions"])
        self.assertTrue(values["Backup required"])
        record["products"]["filament"]["upgrade"] = None
        with self.assertRaises(EvidenceError):
            notes.render(proposal, record)

    def test_unreviewed_compatibility_warns_in_preview_without_fresh_install_or_migration_steps(self) -> None:
        proposal = plan.generate(replace(REQUEST, channel="beta"), HEAD, [], {}, {})
        self.assertIsNone(proposal.review["upgrade"])
        warning = notes.guidance(None)
        self.assertEqual(warning, [notes.UNKNOWN])
        self.assertIn(warning[0], plan.summary(proposal).splitlines())
        self.assertEqual(notes.guidance({"supported_from": []}), warning)

    def test_an_unknown_reviewed_policy_never_becomes_an_upgrade_recommendation(self) -> None:
        request = replace(REQUEST, notes=STANDALONE)
        proposal = plan.generate(request, HEAD, TAGS, PREVIOUS, {}, lambda *_: ["compose.filament.yaml"])
        record = manifest.release(build(SECOND, HEAD, FILAMENT), DAY, PREVIOUS)
        proposal.review["upgrade"] = None
        record["products"]["filament"].pop("upgrade")
        before = sections(proposal, record)["Before installing an updated product"]
        self.assertEqual(before.split("\n\n")[1:], [notes.UNKNOWN])

    def test_mismatched_plan_or_channel_cannot_render_the_alpha_announcement(self) -> None:
        proposal = plan.generate(replace(REQUEST, notes=SHARED), HEAD, TAGS, PREVIOUS, {}, lambda *_: ["Cargo.lock"])
        record = manifest.release(build(SECOND, HEAD, proposal.units), DAY, PREVIOUS)
        for field, value in (("channel", "beta"), ("sha", "a" * 40), ("tag", f"v{FIRST}")):
            with self.subTest(field=field), self.assertRaises(EvidenceError):
                notes.render(proposal, {**record, field: value})
