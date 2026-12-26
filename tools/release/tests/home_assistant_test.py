"""Offline App metadata fixtures. Run as a module with Supervisor's pin to replay the upstream comparisons."""

import itertools
import json
import tempfile
import unittest
from contextlib import redirect_stderr
from dataclasses import asdict
from importlib import import_module, metadata
from io import StringIO
from pathlib import Path
from typing import Any

from tools.release import calver, manifest, products
from tools.release import home_assistant as ha
from tools.release.manifest import EvidenceError, sha256

FIRST = "2026.12.0-alpha.2"
NEXT = "2026.12.0-alpha.10"
ORDER = (
    FIRST,
    NEXT,
    "2026.12.0-beta.1",
    "2026.12.0-beta.10",
    "2026.12.0-rc.1",
    "2026.12.0-rc.10",
    "2026.12.0",
    "2026.12.1-alpha.1",
    "2027.1.0-alpha.1",
    "2027.9.2",
    "2027.9.10",
    "2027.10.0",
)


def release(version: str, sha: str, previous: dict[str, Any] | None = None) -> dict[str, Any]:
    units = products.ALL if previous is None else frozenset({"filament"})
    build = manifest.Evidence(
        version,
        sha,
        units,
        {name: sha256(name.encode()) for name in products.archives(version, units)},
        {ref: sha256(ref.encode()) for ref in products.references(version, units)},
    )
    return manifest.release(build, "2026-12-26", previous or {})


def package(matrix: dict[str, Any], name: str) -> ha.App:
    """Synthetic owner evidence, never a claim about the current publisher."""
    entry = matrix["products"][name]
    image = f"{products.REGISTRY}/fixture-ha-{name}"
    ref = f"{image}:{entry['version']}"
    entry["distributions"].append("home-assistant")
    entry["oci"][ref] = sha256(ref.encode())
    return ha.App(
        version=entry["version"],
        image=image,
        url=f"{products.SOURCE}/releases/tag/v{entry['version']}",
        sha=entry["sha"],
        digest=entry["oci"][ref],
        distribution="home-assistant",
        verified=True,
    )


class Staging(unittest.TestCase):
    def setUp(self) -> None:
        self.first = release(FIRST, "a" * 40)

    def test_current_publisher_stages_nothing_even_with_verified_generic_images(self) -> None:
        self.assertEqual(ha.stage(self.first, {}, {}), {})
        evidence = package(self.first, "filament")
        self.first["products"]["filament"]["distributions"].remove("home-assistant")
        with self.assertRaises(EvidenceError):
            ha.stage(self.first, {"filament": evidence}, {})
        for name in ("printers", "filament"):
            with self.subTest(name=name), self.assertRaises(EvidenceError):
                ha.stage(self.first, {}, {name: evidence})

    def test_filament_update_does_not_change_printers_or_workshop(self) -> None:
        self.first["products"]["printers"] = {
            "status": "updated",
            "version": FIRST,
            "sha": self.first["sha"],
            "distributions": [],
            "oci": {},
        }
        packages = {name: package(self.first, name) for name in ("printers", "workshop", "filament")}
        previous = ha.stage(self.first, packages, {})
        update = release(NEXT, "b" * 40, self.first)
        update["products"]["printers"] = {**self.first["products"]["printers"], "status": "unchanged"}
        evidence = {"filament": package(update, "filament")}
        result = ha.stage(update, evidence, previous)
        self.assertEqual(result, previous | evidence)
        self.assertEqual(result["filament"].version, NEXT)
        self.assertEqual(result["printers"].version, FIRST)
        self.assertEqual(result["printers"].url, f"{products.SOURCE}/releases/tag/v{FIRST}")
        self.assertEqual(ha.stage(update, evidence, result), result)
        with self.assertRaises(EvidenceError):
            ha.stage(self.first, packages, result)
        with self.assertRaises(EvidenceError):
            ha.stage(update, evidence, {})

    def test_skipped_distribution_keeps_last_success_and_no_unchanged_backfill(self) -> None:
        previous = {name: package(self.first, name) for name in ("workshop", "filament")}
        update = release(NEXT, "b" * 40, self.first)
        self.assertEqual(ha.stage(update, {}, previous), previous)
        with self.assertRaises(EvidenceError):
            ha.stage(update, {"workshop": previous["workshop"]}, previous)

    def test_missing_partial_or_conflicting_evidence_cannot_replace_a_package(self) -> None:
        packages = {name: package(self.first, name) for name in ("workshop", "filament")}
        with self.assertRaises(EvidenceError):
            ha.stage(self.first, {"filament": packages["filament"]}, {})
        changed = {**asdict(packages["filament"]), "digest": sha256(b"different")}
        evidence = packages | ha.apps({"filament": changed})
        with self.assertRaises(EvidenceError):
            ha.stage(self.first, evidence, {})
        with self.assertRaises(EvidenceError):
            ha.stage(self.first, packages, evidence)

    def test_cannot_retag_an_old_digest_or_substitute_a_generic_image(self) -> None:
        old = package(self.first, "filament")
        update = release(NEXT, "b" * 40, self.first)
        new = package(update, "filament")
        update["products"]["filament"]["oci"][f"{new.image}:{NEXT}"] = old.digest
        evidence = ha.apps({"filament": {**asdict(new), "digest": old.digest}})
        with self.assertRaises(EvidenceError):
            ha.stage(update, evidence, {"filament": old})
        inventory = update["products"]["filament"]["oci"]
        digest = inventory[f"{products.REGISTRY}/prism3d-filament:{NEXT}"]
        inventory[f"{new.image}:{NEXT}"] = digest
        with self.assertRaises(EvidenceError):
            ha.stage(update, ha.apps({"filament": {**asdict(new), "digest": digest}}), {})
        for image in products.IMAGES:
            with self.subTest(image=image), self.assertRaises(EvidenceError):
                ha.apps({"filament": {**asdict(new), "image": image.repository}})

    def test_only_explicit_verified_app_evidence_with_canonical_notes_and_image(self) -> None:
        record = asdict(package(self.first, "filament"))
        for field, value in (
            ("verified", False),
            ("verified", 1),
            ("distribution", "compose"),
            ("url", f"{products.SOURCE}/releases/tag/v{NEXT}"),
            ("image", f"{record['image']}:alpha"),
            ("image", "ghcr.io/another/app"),
            ("digest", "sha256:1"),
            ("version", manifest.LEGACY),
        ):
            with self.subTest(field=field, value=value), self.assertRaises(EvidenceError):
                ha.apps({"filament": {**record, field: value}})
        for key in ("projects", "postgres"):
            with self.subTest(key=key), self.assertRaises(EvidenceError):
                ha.stage(self.first, ha.apps({"filament": record, key: record}), {})

    def test_reject_invalid_matrix_and_non_alpha_channels(self) -> None:
        for field, value in (
            ("schema", True),
            ("schema", 2),
            ("channel", "beta"),
            ("verified_on", None),
            ("tag", "v2026.12.0-alpha.02"),
            ("tag", f"v{NEXT}"),
            ("sha", "c" * 40),
            ("products", {}),
        ):
            with self.subTest(field=field), self.assertRaises(EvidenceError):
                ha.stage({**self.first, field: value}, {}, {})
        for version in ORDER:
            self.assertIsNotNone(calver.VERSION.fullmatch(version))
            if "-alpha." not in version:
                with self.subTest(version=version), self.assertRaises(EvidenceError):
                    ha.alpha(version)

    def test_cli_failure_does_not_touch_previous_and_retry_stages_a_new_snapshot(self) -> None:
        self.enterContext(redirect_stderr(StringIO()))
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        matrix, evidence, previous, output = (root / name for name in ("matrix", "evidence", "previous", "output"))
        args = ["--matrix", str(matrix), "--previous", str(previous), "--evidence", str(evidence)]
        args.extend(["--output", str(output)])
        app = package(self.first, "filament")
        matrix.write_text(manifest.encoded(self.first))
        previous.write_text("{}")
        for invalid in ("{", '{"filament": {}, "filament": {}}', "{}", "[]"):
            evidence.write_text(invalid)
            self.assertEqual(ha.main(args), 1)
            self.assertFalse(output.exists())
        record = {"filament": asdict(app)}
        evidence.write_text(manifest.encoded(record))
        self.assertEqual(ha.main(args), 0)
        self.assertEqual(json.loads(output.read_text()), record)
        self.assertEqual(ha.main([*args[:-1], str(previous)]), 1)
        self.assertEqual(json.loads(previous.read_text()), {})


if __name__ == "__main__":
    # Discovery stays standard-library-only. This explicit replay requires the cached upstream pin.
    class Supervisor(unittest.TestCase):
        def test_upstream_order_and_update_detection(self) -> None:
            self.assertEqual(metadata.version("awesomeversion"), "25.8.0")
            parse = import_module("awesomeversion").AwesomeVersion
            for value in ORDER:
                parsed = parse(value)
                self.assertTrue(parsed.valid)
                self.assertEqual(parsed.strategy.value, "SemVer" if "-" in value else "CalVer")
                self.assertEqual(str(parsed), value)
                self.assertFalse(parsed != parse(value))
            for before, after in itertools.combinations(map(parse, ORDER), 2):
                self.assertLess(before, after)
                self.assertGreater(after, before)
                self.assertNotEqual(before, after)

    unittest.main()
