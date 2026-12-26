"""Stage App metadata offline from a verified release, verified App packages and the last successful snapshot."""

import argparse
import re
import sys
from collections.abc import Sequence
from dataclasses import asdict, dataclass
from datetime import date
from pathlib import Path
from typing import Any

from tools import process
from tools.release import calver, manifest, products
from tools.release.manifest import EvidenceError

PRODUCTS = manifest.SHIPPING.union(manifest.UNAVAILABLE)
DISTRIBUTION = "home-assistant"


def alpha(version: object) -> tuple[int, int, int, int]:
    if not isinstance(version, str) or (key := calver.alpha_key(version)) is None:
        raise EvidenceError("Expected a canonical calendar alpha")
    return key


def revision(sha: object) -> None:
    if not isinstance(sha, str) or not re.fullmatch("[0-9a-f]{40}", sha):
        raise EvidenceError("Invalid release source SHA")


@dataclass(frozen=True)
class App:
    """Supervisor fields plus the evidence needed to reconcile immutable retries."""

    version: str
    image: str
    url: str
    sha: str
    digest: str
    verified: bool
    distribution: str

    def __post_init__(self) -> None:
        alpha(self.version)
        revision(self.sha)
        if self.verified is not True or self.distribution != DISTRIBUTION:
            raise EvidenceError("Expected verified Home Assistant distribution evidence")
        if self.url != f"{products.SOURCE}/releases/tag/v{self.version}":
            raise EvidenceError("App release notes do not match the product version")
        repository = re.escape(products.REGISTRY) + r"/[a-z0-9]+(?:[._-][a-z0-9]+)*"
        if not isinstance(self.image, str) or not re.fullmatch(repository, self.image):
            raise EvidenceError("Expected an untagged App image repository")
        if self.image in {image.repository for image in products.IMAGES}:
            raise EvidenceError("A generic product image is not an App package")
        manifest.require_inventory({self.image: self.digest}, [self.image])

    def matches(self, entry: dict[str, Any]) -> bool:
        # Do not accept a generic product digest retagged as an App.
        references = [ref for ref, digest in entry["oci"].items() if digest == self.digest]
        source = (entry["version"], entry["sha"])
        return source == (self.version, self.sha) and references == [f"{self.image}:{self.version}"]


def apps(records: dict[str, Any]) -> dict[str, App]:
    if not records.keys() <= PRODUCTS:
        raise EvidenceError("Unknown App product")
    try:
        return {name: App(**data) for name, data in records.items()}
    except TypeError as error:
        raise EvidenceError("Malformed App evidence") from error


def check_header(matrix: dict[str, Any]) -> None:
    if type(matrix.get("schema")) is not int or matrix["schema"] != 1 or matrix.get("channel") != "alpha":
        raise EvidenceError("Expected a schema 1 alpha release")
    if not isinstance(matrix.get("products"), dict) or matrix["products"].keys() != PRODUCTS:
        raise EvidenceError("Incomplete product matrix")
    if not isinstance(matrix.get("support"), dict) or "postgres" not in matrix["support"]:
        raise EvidenceError("Missing schema 1 support inventory")
    revision(matrix.get("sha"))


def release_version(matrix: dict[str, Any]) -> str:
    check_header(matrix)
    try:
        if date.fromisoformat(matrix["verified_on"]).isoformat() != matrix["verified_on"]:
            raise EvidenceError("Expected ISO verification date")
    except (KeyError, ValueError, TypeError) as error:
        raise EvidenceError("Missing or invalid verification date") from error
    tag = matrix.get("tag")
    if not isinstance(tag, str) or not tag.startswith("v"):
        raise EvidenceError("Missing release tag")
    alpha(tag[1:])
    return tag[1:]


def check_product(entry: dict[str, Any], version: str, sha: str) -> None:
    if not isinstance(entry, dict) or not isinstance(entry.get("oci"), dict):
        raise EvidenceError("Missing product package inventory")
    revision(entry.get("sha"))
    key = alpha(entry.get("version"))
    if entry.get("status") == "updated":
        if entry["version"] != version or entry["sha"] != sha:
            raise EvidenceError("Updated product does not match the release")
    elif entry.get("status") != "unchanged" or key >= alpha(version):
        raise EvidenceError("Expected an earlier unchanged product")


def declares_app(entry: dict[str, Any], version: str, sha: str) -> bool:
    if entry == {"status": "unavailable"}:
        return False
    check_product(entry, version, sha)
    distributions = entry.get("distributions")
    if not isinstance(distributions, list) or not distributions:
        raise EvidenceError("Missing product distributions")
    if not all(item in ("compose", "helm", DISTRIBUTION) for item in distributions):
        raise EvidenceError("Unknown product distribution")
    if len(set(distributions)) != len(distributions):
        raise EvidenceError("Duplicate product distribution")
    return DISTRIBUTION in distributions


def updates(matrix: dict[str, Any], previous: dict[str, App]) -> set[str]:
    """Only an explicitly updated distribution can change a successful snapshot."""
    version = release_version(matrix)
    updated = set()
    for name, entry in matrix["products"].items():
        if not declares_app(entry, version, matrix["sha"]):
            continue
        if entry["status"] == "updated":
            updated.add(name)
        elif name not in previous or not previous[name].matches(entry):
            raise EvidenceError(f"Cannot change or invent a carried App for {name}")
    return updated


def check_previous(matrix: dict[str, Any], previous: dict[str, App]) -> None:
    for name, old in previous.items():
        entry = matrix["products"][name]
        if entry["status"] == "unavailable" or alpha(old.version) > alpha(entry["version"]):
            raise EvidenceError(f"Stale or unavailable product for {name}")
        if old.version == entry["version"] and DISTRIBUTION not in entry["distributions"]:
            raise EvidenceError(f"Prior App for {name} conflicts with the product matrix")


def stage(matrix: dict[str, Any], evidence: dict[str, App], previous: dict[str, App]) -> dict[str, App]:
    if updates(matrix, previous) != evidence.keys():
        raise EvidenceError("Expected verified evidence for exactly the updated App distributions")
    check_previous(matrix, previous)
    result = previous.copy()
    for name, app in evidence.items():
        result[name] = advance(name, matrix["products"][name], app, previous.get(name))
    if len({app.image for app in result.values()}) != len(result):
        raise EvidenceError("An App image cannot identify multiple products")
    return result


def advance(name: str, entry: dict[str, Any], app: App, old: App | None) -> App:
    if not app.matches(entry):
        raise EvidenceError(f"Missing or mismatched verified App package for {name}")
    if not old or old == app:
        return app
    if old.version == app.version or old.digest == app.digest or old.image != app.image:
        raise EvidenceError(f"Conflicting retry, retag or repository change for {name}")
    return app


def read(path: Path) -> dict[str, Any]:
    try:
        return manifest.document(path.read_text(encoding="utf-8"))
    except (OSError, ValueError, EvidenceError) as error:
        raise EvidenceError(f"{path}: {error}") from error


def main(argv: Sequence[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("--matrix", "--evidence", "--previous", "--output"):
        parser.add_argument(option, type=Path, required=True)
    args = parser.parse_args(argv)

    def run() -> None:
        result = stage(read(args.matrix), apps(read(args.evidence)), apps(read(args.previous)))
        data = manifest.encoded({name: asdict(app) for name, app in result.items()})
        try:
            with args.output.open("x") as output:
                output.write(data)
        except OSError as error:
            raise EvidenceError(f"Cannot stage App snapshot: {error}") from error

    return process.exit_status(run)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
