"""Read immutable GitHub releases for the static Install guides. No uploads or deployments."""

import argparse
import sys
import tarfile
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from tools import process
from tools.release import history, products
from tools.release.calver import channel_key
from tools.release.manifest import EvidenceError, document, encoded, sha256
from tools.release.package_alpha import BUNDLES


def install_matrix(items: list[dict[str, Any]], tag: str, sha: str) -> dict[str, Any]:
    """Require a current, eligible release; never expose a development or alpha package."""
    channel = "beta" if channel_key(tag[1:], "beta") else "stable"
    if not tag.startswith("v") or not channel_key(tag[1:], channel):
        raise EvidenceError("Public Install guides require a beta or stable release")
    matrix = history.public_matrix(items, channel)
    if matrix["tag"] != tag or matrix["sha"] != sha:
        raise EvidenceError("Release matrix does not identify this site candidate")
    return matrix


def compose_file(version: str, name: str, digest: str, member: str) -> str:
    """Read just the release's Compose file; never unpack or execute the bundle."""
    with TemporaryDirectory() as temp:
        archive = Path(temp) / name
        process.run(["gh", "release", "download", f"v{version}", "-R", products.REPOSITORY, "-p", name, "-O", archive])
        if sha256(archive.read_bytes()) != digest:
            raise EvidenceError(f"Archive digest mismatch: {name}")
        with tarfile.open(archive, "r:gz") as bundle:
            matches = [entry for entry in bundle if entry.name == member]
            if len(matches) != 1 or not matches[0].isfile():
                raise EvidenceError(f"Missing or ambiguous {member} in {name}")
            stream = bundle.extractfile(matches[0])
            if stream is None:
                raise EvidenceError(f"Unreadable {member} in {name}")
            with stream:
                return stream.read().decode()


def guide(unit: str, record: dict[str, Any]) -> dict[str, str]:
    version = record["version"]
    chart = products.CHARTS[unit]
    bundle = next(item for item in BUNDLES if item.product == chart)
    name = products.compose_archive(chart, version)
    download = record["downloads"][name]
    # A carried product keeps its own reviewed instructions, including the exact start commands.
    path = f"{record['sha']}:site/install/{unit}/instructions.json"
    instructions = document(process.output(["git", "show", path]))
    for field in ("requirements", "start", "open", "helm"):
        if not isinstance(instructions.get(field), str) or not instructions[field].strip():
            raise EvidenceError(f"Missing {field} instructions at {path}")
    helm = instructions["helm"]
    if f"oci://{products.REGISTRY}/charts/{chart}" not in helm or version not in helm:
        raise EvidenceError(f"Wrong Helm release at {path}")
    if download["url"] not in instructions["start"]:
        raise EvidenceError(f"Wrong Compose download at {path}")
    sample = compose_file(version, name, download["digest"], bundle.base)
    return {
        "version": version,
        "file": bundle.base,
        "compose": sample,
        "requirements": instructions["requirements"],
        "start": instructions["start"],
        "open": instructions["open"],
        "helm": helm,
    }


def prepare(tag: str, sha: str) -> dict[str, Any]:
    matrix = install_matrix(history.releases(), tag, sha)
    return {
        "tag": tag,
        "channel": matrix["channel"],
        "guides": {unit: guide(unit, matrix["products"][unit]) for unit in sorted(products.APPLICATIONS)},
    }


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--github", action="store_true", required=True)
    parser.add_argument("tag")
    parser.add_argument("sha")
    parser.add_argument("output", type=Path)
    args = parser.parse_args(argv)

    def run() -> None:
        try:
            data = prepare(args.tag, args.sha)
            with args.output.open("x") as file:
                file.write(encoded(data))
        except (OSError, KeyError, TypeError, ValueError, tarfile.TarError) as error:
            raise EvidenceError(f"Invalid or missing site release input: {error}") from error

    return process.exit_status(run)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
