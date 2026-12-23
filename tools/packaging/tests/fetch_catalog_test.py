import hashlib
import json
import os
import subprocess
import unittest
from dataclasses import dataclass
from pathlib import Path
from tempfile import TemporaryDirectory

from tools.process import ROOT

SCRIPT = ROOT / "docker/fetch-catalog.sh"
PIN = ROOT / "docker/filament-catalog.Dockerfile"
REPOSITORY = "ghcr.io/example/filament-catalog"
ARTIFACT_TYPE = "application/vnd.burdick-dev.filament-catalog.v9"

# Serves a registry from a folder and logs every reference it is asked for.
# oras manifest fetch --output <file> <reference> | oras blob fetch --output <file> <repo@digest>
ORAS = """#!/bin/sh
set -eu
kind=$1 out=$4 reference=$5
echo "$kind $reference" >> "$ORAS_LOG"
file=$(printf '%s' "$reference" | sed 's|/|%2F|g')
case $kind in
  manifest) cp "$ORAS_REGISTRY/manifests/$file" "$out" ;;
  blob) cp "$ORAS_REGISTRY/blobs/$file" "$out" ;;
esac
"""


def sha256(data: str) -> str:
    return hashlib.sha256(data.encode()).hexdigest()


def key(reference: str) -> str:
    """Give the file name a reference is stored under."""
    return reference.replace("/", "%2F")


@dataclass(frozen=True)
class Fetched:
    """What one run did: its exit status, the first reference it asked for and the version it wrote."""

    status: int
    asked: str | None
    version: str | None


class FetchCatalog(unittest.TestCase):
    def setUp(self) -> None:
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.registry = self.root / "registry"
        self.out = self.root / "catalog"
        self.log = self.root / "oras.log"
        for folder in (self.registry / "manifests", self.registry / "blobs", self.root / "bin"):
            folder.mkdir(parents=True)
        oras = self.root / "bin/oras"
        oras.write_text(ORAS)
        oras.chmod(0o755)
        self.digests = {
            "2026.12.12.2": self.publish(REPOSITORY, "2026.12.12.2"),
            "2026.12.12.3": self.publish(REPOSITORY, "2026.12.12.3"),
            "4": self.publish(REPOSITORY, "4", "application/vnd.burdick-dev.filament-catalog.v4"),
        }
        self.publish("localhost:5000/filament-catalog", "2026.12.12.2")

    def publish(self, repository: str, version: str, artifact_type: str = ARTIFACT_TYPE) -> str:
        """Put one catalog version in the registry and return its manifest digest."""
        sqlite = f"catalog {version}"
        files = {"catalog.sqlite.gz": sha256(sqlite)}
        manifest = json.dumps(
            {"version": version, "license": "MIT", "attribution": "Credit.", "sources": [], "files": files}
        )
        layers = []
        for title, data in (("manifest.json", manifest), ("catalog.sqlite.gz", sqlite)):
            digest = f"sha256:{sha256(data)}"
            (self.registry / "blobs" / key(f"{repository}@{digest}")).write_text(data)
            layers.append({"digest": digest, "annotations": {"org.opencontainers.image.title": title}})
        oci = json.dumps({"artifactType": artifact_type, "layers": layers})
        digest = f"sha256:{sha256(oci)}"
        for reference in (f"{repository}:{version}", f"{repository}@{digest}"):
            (self.registry / "manifests" / key(reference)).write_text(oci)
        return digest

    def fetch(self, pinned: str, override: str | None = None) -> Fetched:
        """Run the script with the pin file holding `pinned`, and the override when one is given."""
        pin = self.root / "filament-catalog.Dockerfile"
        pin.write_text(f"# The pin.\nFROM {pinned}\n")
        env = {
            "PATH": f"{self.root / 'bin'}:{os.environ['PATH']}",
            "TMPDIR": str(self.root),
            "ORAS_LOG": str(self.log),
            "ORAS_REGISTRY": str(self.registry),
        }
        if override is not None:
            env["FILAMENT_CATALOG_REFERENCE"] = override
        run = subprocess.run(["sh", SCRIPT, pin, self.out], env=env, capture_output=True, check=False)
        asked = self.log.read_text().splitlines()[0] if self.log.exists() else None
        manifest = self.out / "manifest.json"
        version = json.loads(manifest.read_text())["version"] if manifest.exists() else None
        return Fetched(run.returncode, asked, version)

    def test_a_tag_and_a_digest_fetch_the_manifest_by_its_digest(self) -> None:
        digest = self.digests["2026.12.12.2"]
        self.assertEqual(
            self.fetch(f"{REPOSITORY}:2026.12.12.2@{digest}"),
            Fetched(0, f"manifest {REPOSITORY}@{digest}", "2026.12.12.2"),
        )

    def test_a_digest_alone_fetches_by_the_digest(self) -> None:
        digest = self.digests["2026.12.12.3"]
        self.assertEqual(
            self.fetch(f"{REPOSITORY}@{digest}"), Fetched(0, f"manifest {REPOSITORY}@{digest}", "2026.12.12.3")
        )

    def test_a_tag_alone_fetches_by_the_tag(self) -> None:
        self.assertEqual(
            self.fetch(f"{REPOSITORY}:2026.12.12.3"),
            Fetched(0, f"manifest {REPOSITORY}:2026.12.12.3", "2026.12.12.3"),
        )

    def test_a_registrys_port_is_not_taken_for_a_tag(self) -> None:
        digest = self.digests["2026.12.12.2"]
        self.assertEqual(
            self.fetch(f"localhost:5000/filament-catalog:2026.12.12.2@{digest}"),
            Fetched(0, f"manifest localhost:5000/filament-catalog@{digest}", "2026.12.12.2"),
        )

    def test_a_tag_that_is_not_the_version_the_manifest_names_is_refused_and_the_catalog_kept(self) -> None:
        kept = {
            "manifest.json": json.dumps({"version": "kept"}),
            "catalog.sqlite.gz": "the catalog already there",
            "licenses/filament-catalog.txt": "its license",
        }
        (self.out / "licenses").mkdir(parents=True)
        for name, data in kept.items():
            (self.out / name).write_text(data)
        fetched = self.fetch(f"{REPOSITORY}:2026.12.12.3@{self.digests['2026.12.12.2']}")
        self.assertNotEqual(fetched.status, 0)
        self.assertEqual({name: (self.out / name).read_text() for name in kept}, kept)

    def test_a_catalog_of_another_schemas_artifact_type_is_refused_and_nothing_written(self) -> None:
        fetched = self.fetch(f"{REPOSITORY}:4@{self.digests['4']}")
        self.assertNotEqual(fetched.status, 0)
        self.assertFalse(self.out.exists())

    def test_a_reference_with_neither_a_tag_nor_a_digest_is_refused_before_asking_the_registry(self) -> None:
        fetched = self.fetch(REPOSITORY)
        self.assertNotEqual(fetched.status, 0)
        self.assertEqual((fetched.asked, fetched.version), (None, None))

    def test_the_override_takes_the_place_of_the_pin(self) -> None:
        pinned = f"{REPOSITORY}:2026.12.12.2@{self.digests['2026.12.12.2']}"
        self.assertEqual(
            self.fetch(pinned, f"{REPOSITORY}:2026.12.12.3"),
            Fetched(0, f"manifest {REPOSITORY}:2026.12.12.3", "2026.12.12.3"),
        )

    def test_an_empty_override_leaves_the_pin(self) -> None:
        digest = self.digests["2026.12.12.2"]
        self.assertEqual(
            self.fetch(f"{REPOSITORY}:2026.12.12.2@{digest}", ""),
            Fetched(0, f"manifest {REPOSITORY}@{digest}", "2026.12.12.2"),
        )

    def test_the_repositorys_pin_names_a_version_and_a_sha256_digest(self) -> None:
        (reference,) = [line.removeprefix("FROM ") for line in PIN.read_text().splitlines() if line.startswith("FROM ")]
        tagged, _, digest = reference.partition("@")
        repository, _, version = tagged.rpartition(":")
        algorithm, _, value = digest.partition(":")
        self.assertEqual(repository, "ghcr.io/burdick-dev/filament-catalog")
        self.assertTrue(all(part.isdecimal() for part in version.split(".")), version)
        self.assertEqual((algorithm, len(value)), ("sha256", 64))
        self.assertEqual(f"{int(value, 16):064x}", value)
