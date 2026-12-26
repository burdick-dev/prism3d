"""Publish Prism3D alpha packages to GHCR. Only the publish workflow calls the write commands."""

import argparse
import enum
import json
import os
import re
import sys
from collections.abc import Mapping, Sequence
from datetime import UTC, datetime
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import Any

from tools import process
from tools.process import ToolError
from tools.release import announce, manifest, package_alpha, products
from tools.release import plan as planner
from tools.release.calver import alpha_key
from tools.release.products import ALL

REPOSITORY = products.REPOSITORY
REGISTRY = products.REGISTRY
SOURCE = products.SOURCE
IMAGES = {image.target: image.name for image in products.IMAGES}
CHARTS = products.charts(ALL)
ARCHES = ("amd64", "arm64")


class Reason(enum.Enum):
    """Why a release step refused to go on."""

    MISSING_CONTEXT = "The GitHub Actions context for this run is missing"
    WRONG_REPOSITORY = "Only burdick-dev/prism3d publishes"
    PUBLISHING_DISABLED = "Publishing is disabled"
    NOT_A_NEW_PROTECTED_TAG = "Expected the push that created a protected tag"
    BAD_COMMIT = "Expected a full commit SHA"
    NOT_AN_ALPHA_TAG = "Expected a calendar tag such as v2026.12.0-alpha.1"
    WRONG_CHECKOUT = "Checked out commit does not match the event"
    NOT_ON_MAIN = "The commit is not on main"
    TAG_MOVED = "Release tag does not identify this commit"
    INVALID_SELECTION = "Expected known release units including at least one application"
    UNKNOWN_ARCHITECTURE = "Unknown architecture"
    BAD_DIGEST = "Invalid OCI digest"
    REGISTRY_UNREADABLE = "Cannot tell whether the package exists"
    WOULD_REPLACE = "Refusing to replace a published package"
    MISSING_SBOM = "Missing SPDX SBOM"
    WRONG_PROVENANCE = "Unexpected provenance"
    INCOMPLETE_MANIFEST = "Missing or unexpected package in the release manifest"
    DIGEST_CHANGED = "A published digest changed"
    CHART_DIFFERS = "Chart differs from the release download"
    WOULD_MOVE_BACK = "Refusing to move alpha backwards"
    ALIAS_DRIFT = "Unselected image alias differs from the published baseline; reconcile or explicitly include it"


class ReleaseError(ToolError):
    """A release step stopped before doing harm. Tests and callers read the reason, not the text."""

    def __init__(self, reason: Reason, subject: str = "") -> None:
        super().__init__(f"{reason.value}: {subject}" if subject else reason.value)
        self.reason = reason
        self.subject = subject


def read(*command: str) -> str:
    """Return what a read-only command printed, without the trailing newline."""
    return process.output(command).strip()


def succeeds(*command: str) -> bool:
    """Say whether a read-only command exits zero."""
    return process.run(command, capture=True, check=False).returncode == 0


def write(*command: str) -> None:
    """Run a command that pushes, signs or tags. Only assemble and promote reach this."""
    process.run(command)


def version_for(ref: str, sha: str) -> str:
    """Return the version an alpha tag names, refusing anything else."""
    if not re.fullmatch("[0-9a-f]{40}", sha):
        raise ReleaseError(Reason.BAD_COMMIT)
    prefix = "refs/tags/v"
    version = ref.removeprefix(prefix)
    if not ref.startswith(prefix) or alpha_key(version) is None:
        raise ReleaseError(Reason.NOT_AN_ALPHA_TAG)
    return version


def check_event(env: Mapping[str, str], event: Mapping[str, Any]) -> None:
    """Refuse to plan a release unless this run is the push that created a protected tag here."""
    if env.get("GHCR_PUBLISH") != "true":
        raise ReleaseError(Reason.PUBLISHING_DISABLED)
    if env.get("GITHUB_REPOSITORY") != REPOSITORY:
        raise ReleaseError(Reason.WRONG_REPOSITORY)
    pushed_tag = env.get("GITHUB_EVENT_NAME") == "push" and env.get("GITHUB_REF_TYPE") == "tag"
    protected = env.get("GITHUB_REF_PROTECTED") == "true"
    created = event.get("created") is True and event.get("deleted") is False
    if not (pushed_tag and protected and created):
        raise ReleaseError(Reason.NOT_A_NEW_PROTECTED_TAG)


def plan(ref: str, sha: str) -> str:
    """Return the version to release once the checkout, main and the tag all agree on the commit."""
    version = version_for(ref, sha)
    if read("git", "rev-parse", "HEAD") != sha:
        raise ReleaseError(Reason.WRONG_CHECKOUT)
    if not succeeds("git", "merge-base", "--is-ancestor", sha, "origin/main"):
        raise ReleaseError(Reason.NOT_ON_MAIN)
    if read("git", "rev-parse", f"{ref}^{{commit}}") != sha:
        raise ReleaseError(Reason.TAG_MOVED)
    return version


def require_selection(units: frozenset[str]) -> None:
    if not products.valid_selection(units):
        raise ReleaseError(Reason.INVALID_SELECTION)


def bake(version: str, sha: str, arch: str, units: frozenset[str] = ALL) -> dict[str, Any]:
    """Bake selected targets together on each native runner to share expensive Rust layers."""
    require_selection(units)
    if arch not in ARCHES:
        raise ReleaseError(Reason.UNKNOWN_ARCHITECTURE, arch)
    args = {
        "VITE_PRISM3D_BUILD": sha,
        "VITE_PRISM3D_VERSION": version,
        "VITE_PRISM3D_PUBLISHED": "true",
        "VITE_PRISM3D_RELEASE_TAG": f"v{version}",
    }
    labels = {
        "org.opencontainers.image.source": SOURCE,
        "org.opencontainers.image.revision": sha,
        "org.opencontainers.image.version": version,
    }
    targets: dict[str, Any] = {}
    for image in products.images(units):
        targets[image.target] = {
            "target": image.target,
            "platforms": [f"linux/{arch}"],
            "args": args,
            "labels": labels,
            "attest": ["type=provenance,mode=max", "type=sbom"],
            "output": [f"type=image,name={image.repository},push-by-digest=true,name-canonical=true,push=true"],
        }
    return {"group": {"default": {"targets": list(targets)}}, "target": targets}


def digest(value: str) -> str:
    """Return the value when it is a sha256 OCI digest."""
    if not re.fullmatch("sha256:[0-9a-f]{64}", value):
        raise ReleaseError(Reason.BAD_DIGEST, value)
    return value


def resolve(ref: str) -> str:
    """Return the digest a reference points at."""
    return digest(read("oras", "resolve", ref))


def existing_digest(ref: str) -> str | None:
    """Return the digest already published for a reference, or None when the tag is unused."""
    result = process.run(["oras", "resolve", ref], capture=True, check=False)
    if not result.returncode:
        return digest(result.stdout.strip())
    # Auth failures, throttling and network errors must not look like an unused tag.
    if not result.stderr.strip().endswith(f"{ref}: not found"):
        raise ReleaseError(Reason.REGISTRY_UNREADABLE, ref)
    return None


def references(version: str, units: frozenset[str] = ALL) -> list[str]:
    return products.references(version, units)


def chart_matches(ref: str, directory: Path) -> bool:
    """Say whether the published chart has the same bytes as the release download."""
    repo, tag = ref.rsplit(":", 1)
    name = products.chart_archive(repo.split("/")[-1], tag)
    with TemporaryDirectory() as temp:
        read("helm", "pull", f"oci://{repo}", "--version", tag, "--destination", temp)
        return (Path(temp) / name).read_bytes() == (directory / name).read_bytes()


def index_commands(version: str, sha: str, directory: Path, units: frozenset[str] = ALL) -> dict[str, list[str]]:
    """Return the command that joins both architectures into each versioned image index."""
    builds = [json.loads((directory / f"{arch}.json").read_text()) for arch in ARCHES]
    commands = {}
    for image in products.images(units):
        repo = image.repository
        inputs = [f"{repo}@{digest(build[image.target]['containerimage.digest'])}" for build in builds]
        ref = image.reference(version)
        commands[ref] = [
            "docker",
            "buildx",
            "imagetools",
            "create",
            "--tag",
            ref,
            "--annotation",
            f"index:org.opencontainers.image.source={SOURCE}",
            "--annotation",
            f"index:org.opencontainers.image.revision={sha}",
            *inputs,
        ]
    return commands


def check_attestations(image: str, sha: str) -> None:
    """Refuse to sign an image that lacks an SBOM or was not built from this commit."""
    inspect = ["docker", "buildx", "imagetools", "inspect", image, "--format"]
    provenance = json.loads(read(*inspect, "{{json .Provenance}}"))
    sbom = json.loads(read(*inspect, "{{json .SBOM}}"))
    for arch in ARCHES:
        platform = f"linux/{arch}"
        if not sbom.get(platform, {}).get("SPDX"):
            raise ReleaseError(Reason.MISSING_SBOM, f"{image} {platform}")
        predicate = provenance[platform]["SLSA"]
        vcs = predicate["runDetails"]["metadata"]["buildkit_metadata"]["vcs"]
        if vcs["revision"] != sha or vcs["source"].removesuffix(".git") != SOURCE:
            raise ReleaseError(Reason.WRONG_PROVENANCE, f"{image} {platform}")


def matching_packages(
    version: str, directory: Path, commands: Mapping[str, Sequence[str]], units: frozenset[str] = ALL
) -> dict[str, str]:
    """Check every destination before writing, including on partial-run retries."""
    published = {}
    for ref in references(version, units):
        existing = existing_digest(ref)
        if not existing:
            continue
        if ref in commands:
            index = read("oras", "manifest", "fetch", ref)
            matches = json.loads(index) == json.loads(read(*commands[ref], "--dry-run"))
        else:
            matches = chart_matches(ref, directory)
        if not matches:
            raise ReleaseError(Reason.WOULD_REPLACE, ref)
        published[ref] = existing
    return published


def assemble(version: str, sha: str, directory: Path, units: frozenset[str] = ALL) -> None:
    """Publish and sign the image indexes and push the charts, then record every digest."""
    require_selection(units)
    commands = index_commands(version, sha, directory, units)
    published = matching_packages(version, directory, commands, units)
    for ref, command in commands.items():
        repo = ref.rsplit(":", 1)[0]
        if ref not in published:
            metadata = directory / f"{repo.split('/')[-1]}-index.json"
            write(*command, "--metadata-file", str(metadata))
            published[ref] = digest(json.loads(metadata.read_text())["containerimage.descriptor"]["digest"])
        image = f"{repo}@{published[ref]}"
        check_attestations(image, sha)
        write("cosign", "sign", "--yes", image)
    for chart in products.charts(units):
        ref = products.chart_reference(chart, version)
        if ref not in published:
            archive = directory / products.chart_archive(chart, version)
            write("helm", "push", str(archive), f"oci://{REGISTRY}/charts")
            published[ref] = resolve(ref)
    (directory / "digests.json").write_text(json.dumps(published, indent=2) + "\n")


def published_refs(version: str, directory: Path, units: frozenset[str] = ALL) -> dict[str, str]:
    """Return the recorded digests once the registry still serves exactly those."""
    require_selection(units)
    published: dict[str, str] = json.loads((directory / "digests.json").read_text())
    if set(published) != set(references(version, units)):
        raise ReleaseError(Reason.INCOMPLETE_MANIFEST)
    for ref, expected in published.items():
        if resolve(ref) != digest(expected):
            raise ReleaseError(Reason.DIGEST_CHANGED, ref)
    return published


def verify(version: str, directory: Path, units: frozenset[str] = ALL) -> list[str]:
    """Run on a fresh runner without GHCR credentials, including for the first alpha."""
    public = []
    for ref, value in published_refs(version, directory, units).items():
        repo = ref.rsplit(":", 1)[0]
        if "/charts/" in ref:
            if not chart_matches(ref, directory):
                raise ReleaseError(Reason.CHART_DIFFERS, ref)
        else:
            read(
                "cosign",
                "verify",
                f"{repo}@{value}",
                "--certificate-identity",
                f"{SOURCE}/.github/workflows/publish.yml@refs/tags/v{version}",
                "--certificate-oidc-issuer",
                "https://token.actions.githubusercontent.com",
            )
            with TemporaryDirectory() as temp:
                for arch in ARCHES:
                    read(
                        "oras",
                        "cp",
                        "--to-oci-layout",
                        "--platform",
                        f"linux/{arch}",
                        f"{repo}@{value}",
                        f"{temp}:{arch}",
                    )
        public.append(ref)
    return public


def newest(tags: Sequence[str]) -> str | None:
    """Only calendar alphas are candidates for the rolling channel."""
    versions = ((key, tag) for tag in tags if (key := alpha_key(tag)) is not None)
    latest = max(versions, default=None)
    return latest[1] if latest else None


def promote(version: str, directory: Path, units: frozenset[str] = ALL) -> None:
    """Check every selected image's own alpha history before moving any rolling tag."""
    published = published_refs(version, directory, units)
    images = {image.repository: published[image.reference(version)] for image in products.images(units)}
    for repo in images:
        latest = newest(read("oras", "repo", "tags", repo).splitlines())
        if version != latest:
            raise ReleaseError(Reason.WOULD_MOVE_BACK, f"{repo}: {latest}")
    for repo, value in images.items():
        write("oras", "tag", f"{repo}@{value}", "alpha")


def check_unchanged(approved: planner.Plan) -> None:
    """A failed earlier announcement must not leave an orphan alias behind a carried record."""
    prior = manifest.entries(approved.previous)
    for image in products.images(ALL - approved.units):
        original = prior[image.unit]
        ref = image.reference(original["version"])
        if resolve(f"{image.repository}:alpha") != original["oci"][ref]:
            raise ReleaseError(Reason.ALIAS_DRIFT, image.repository)


def finish(operation: str, directory: Path, evidence: manifest.Evidence, approved: planner.Plan) -> None:
    """Only public verification creates the matrix. Promotion and announcement must reproduce it."""
    version, units = evidence.version, evidence.units
    path = directory / "release.json"
    if operation == "verify":
        for public in verify(version, directory, units):
            print("Public:", public)
        record = manifest.release(evidence, datetime.now(UTC).date().isoformat(), approved.previous)
        path.write_text(manifest.encoded(record))
        return
    contents = path.read_bytes()
    verified = manifest.document(contents.decode())
    expected = manifest.release(evidence, verified.get("verified_on", ""), approved.previous)
    if contents != manifest.encoded(expected).encode():
        raise ReleaseError(Reason.INCOMPLETE_MANIFEST)
    if operation == "promote":
        check_unchanged(approved)
        promote(version, directory, units)
    elif operation == "announce":
        announce.publish(approved, directory, evidence.downloads, verified)
    else:
        raise ReleaseError(Reason.MISSING_CONTEXT)


def execute(operation: str, argument: str, version: str, sha: str, approved: planner.Plan) -> None:
    """Every stage uses the same selection, including on a fresh runner after a failure."""
    units = approved.units
    require_selection(units)
    if operation == "plan":
        package_alpha.package(version, argument, units=units)
        return
    if operation == "bake":
        print(json.dumps(bake(version, sha, argument, units)))
        return

    directory = Path(argument)
    downloads = manifest.staged_downloads(version, units, directory)
    if operation == "assemble":
        check_unchanged(approved)
        assemble(version, sha, directory, units)
        return
    digests = manifest.document((directory / "digests.json").read_text())
    evidence = manifest.Evidence(version, sha, units, downloads, digests)
    finish(operation, directory, evidence, approved)


def release(operation: str, argument: str | None, env: Mapping[str, str]) -> None:
    """Check the event, checkout, approved plan and published history on every runner."""
    if "GITHUB_REF" not in env or "GITHUB_SHA" not in env:
        raise ReleaseError(Reason.MISSING_CONTEXT)
    ref, sha = env["GITHUB_REF"], env["GITHUB_SHA"]
    event_path = env.get("GITHUB_EVENT_PATH")
    if not argument:
        raise ReleaseError(Reason.MISSING_CONTEXT)
    try:
        event = manifest.document(Path(event_path).read_text()) if event_path else {}
        check_event(env, event)
        version = plan(ref, sha)
        approved = planner.approved(version, sha, announcing=operation == "announce")
        # Only gh needs this for history reads. In particular, public verification is anonymous.
        if operation != "announce":
            os.environ.pop("GH_TOKEN", None)
        execute(operation, argument, version, sha, approved)
    except (OSError, KeyError, ValueError) as error:
        raise ToolError(f"Invalid or missing {operation} input: {error}") from error


def main(argv: Sequence[str]) -> int:
    """Parse the operation and its package directory or native architecture."""
    parser = argparse.ArgumentParser(prog="python3 -m tools.release.ghcr", description=__doc__)
    steps = parser.add_subparsers(dest="operation", required=True)
    steps.add_parser("bake", help="print the Bake file for one architecture").add_argument("argument", metavar="ARCH")
    for name in ("plan", "assemble", "verify", "promote", "announce"):
        steps.add_parser(name).add_argument("argument", metavar="DIRECTORY")
    options = parser.parse_args(argv)
    return process.exit_status(lambda: release(options.operation, options.argument, os.environ))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
