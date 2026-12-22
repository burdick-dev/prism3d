"""Build and promote Prism3D alpha packages. Only the workflow calls the write commands."""

import json
import os
import re
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

REGISTRY = "ghcr.io/burdick-dev"
SOURCE = "https://github.com/burdick-dev/prism3d"
IMAGES = {
    "prism3d": "prism3d",
    "filament": "prism3d-filament",
    "projects": "prism3d-projects",
    "prism3d-usb": "prism3d-usb",
}
CHARTS = ("prism3d", "filament", "prism3d-postgres")
ARCHES = ("amd64", "arm64")
NUMBER = r"(?:0|[1-9][0-9]*)"
ALPHA = re.compile(rf"v{NUMBER}\.{NUMBER}\.{NUMBER}-alpha\.[1-9][0-9]*")


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def version_for(ref, sha):
    if not re.fullmatch("[0-9a-f]{40}", sha):
        raise ValueError("Expected a full commit SHA")
    if ref == "refs/heads/main":
        return f"sha-{sha}"
    tag = ref.removeprefix("refs/tags/")
    if not ref.startswith("refs/tags/") or not ALPHA.fullmatch(tag) or len(tag) > 128:
        raise ValueError("Expected main or an exact vX.Y.Z-alpha.N tag")
    return tag[1:]


def plan(ref, sha):
    version = version_for(ref, sha)
    if run("git", "rev-parse", "HEAD") != sha:
        raise ValueError("Checked out commit does not match the event")
    subprocess.run(["git", "merge-base", "--is-ancestor", sha, "origin/main"], check=True)
    if ref != "refs/heads/main":
        if run("git", "rev-parse", f"{ref}^{{commit}}") != sha:
            raise ValueError("Release tag does not identify this commit")
        for chart in ("prism3d", "filament", "postgres"):
            if not Path("docker", chart, "Chart.yaml").is_file():
                raise ValueError("Merge the packaging changes from #584 before tagging an alpha")
    print(f"version={version}")


def bake(version, sha, arch):
    """Bake all four targets together on each native runner to share expensive Rust layers."""
    if arch not in ARCHES:
        raise ValueError("Unknown architecture")
    alpha = not version.startswith("sha-")
    args = {
        "VITE_PRISM3D_BUILD": sha,
        "VITE_PRISM3D_VERSION": version if alpha else "edge",
        "VITE_PRISM3D_PUBLISHED": str(alpha).lower(),
        "VITE_PRISM3D_RELEASE_TAG": f"v{version}" if alpha else "",
    }
    labels = {
        "org.opencontainers.image.source": SOURCE,
        "org.opencontainers.image.revision": sha,
        "org.opencontainers.image.version": version,
    }
    targets = {}
    for target, image in IMAGES.items():
        targets[target] = {
            "target": target,
            "platforms": [f"linux/{arch}"],
            "args": args,
            "labels": labels,
            "attest": ["type=provenance,mode=max", "type=sbom"],
            "output": [
                f"type=image,name={REGISTRY}/{image},push-by-digest=true,name-canonical=true,push=true"
            ],
        }
    return {"group": {"default": {"targets": list(targets)}}, "target": targets}


def digest(value):
    if not re.fullmatch("sha256:[0-9a-f]{64}", value):
        raise ValueError("Invalid OCI digest")
    return value


def resolve(ref):
    return digest(run("oras", "resolve", ref))


def existing_digest(ref):
    # Auth failures, throttling and network errors must not look like an unused tag.
    result = subprocess.run(["oras", "resolve", ref], check=False, capture_output=True, text=True)
    if not result.returncode:
        return digest(result.stdout.strip())
    if not result.stderr.strip().endswith(f"{ref}: not found"):
        raise RuntimeError(f"Cannot check {ref}: {result.stderr}")
    return None


def references(version):
    refs = [f"{REGISTRY}/{name}:{version}" for name in IMAGES.values()]
    if not version.startswith("sha-"):
        refs.extend(f"{REGISTRY}/charts/{name}:{version}" for name in CHARTS)
    return refs


def chart_matches(ref, directory):
    repo, tag = ref.rsplit(":", 1)
    name = f"{repo.split('/')[-1]}-{tag}.tgz"
    with TemporaryDirectory() as temp:
        run("helm", "pull", f"oci://{repo}", "--version", tag, "--destination", temp)
        return (Path(temp) / name).read_bytes() == (directory / name).read_bytes()


def index_commands(version, sha, directory):
    builds = [json.loads((directory / f"{arch}.json").read_text()) for arch in ARCHES]
    commands = {}
    for target, image in IMAGES.items():
        repo = f"{REGISTRY}/{image}"
        inputs = [f"{repo}@{digest(build[target]['containerimage.digest'])}" for build in builds]
        ref = f"{repo}:{version}"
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


def check_attestations(image, sha):
    inspect = ["docker", "buildx", "imagetools", "inspect", image, "--format"]
    provenance = json.loads(run(*inspect, "{{json .Provenance}}"))
    sbom = json.loads(run(*inspect, "{{json .SBOM}}"))
    for arch in ARCHES:
        platform = f"linux/{arch}"
        if not sbom.get(platform, {}).get("SPDX"):
            raise ValueError(f"Missing SPDX SBOM for {image} {platform}")
        predicate = provenance[platform]["SLSA"]
        vcs = predicate["runDetails"]["metadata"]["buildkit_metadata"]["vcs"]
        if vcs["revision"] != sha or vcs["source"].removesuffix(".git") != SOURCE:
            raise ValueError(f"Unexpected provenance for {image} {platform}")


def matching_packages(version, directory, commands):
    """Check every destination before writing, including on partial-run retries."""
    published = {}
    for ref in references(version):
        existing = existing_digest(ref)
        if not existing:
            continue
        if ref in commands:
            index = run("oras", "manifest", "fetch", ref)
            matches = json.loads(index) == json.loads(run(*commands[ref], "--dry-run"))
        else:
            matches = chart_matches(ref, directory)
        if not matches:
            raise ValueError(f"Refusing to replace {ref}")
        published[ref] = existing
    return published


def assemble(version, sha, directory):
    commands = index_commands(version, sha, directory)
    published = matching_packages(version, directory, commands)
    for ref, command in commands.items():
        repo = ref.rsplit(":", 1)[0]
        if ref not in published:
            metadata = directory / f"{repo.split('/')[-1]}-index.json"
            subprocess.run([*command, "--metadata-file", str(metadata)], check=True)
            published[ref] = digest(json.loads(metadata.read_text())["containerimage.descriptor"]["digest"])
        image = f"{repo}@{published[ref]}"
        check_attestations(image, sha)
        subprocess.run(["cosign", "sign", "--yes", image], check=True)
    for ref in references(version):
        if ref not in published:
            chart = ref.split("/")[-1].split(":")[0]
            archive = directory / f"{chart}-{version}.tgz"
            subprocess.run(["helm", "push", str(archive), f"oci://{REGISTRY}/charts"], check=True)
            published[ref] = resolve(ref)
    (directory / "digests.json").write_text(json.dumps(published, indent=2) + "\n")


def published_refs(version, directory):
    published = json.loads((directory / "digests.json").read_text())
    if set(published) != set(references(version)):
        raise ValueError("Missing or unexpected package in the release manifest")
    for ref, expected in published.items():
        if resolve(ref) != digest(expected):
            raise ValueError(f"Digest changed for {ref}")
    return published


def verify(version, directory):
    """Run on a fresh runner without GHCR credentials, including for the first alpha."""
    for ref, value in published_refs(version, directory).items():
        repo = ref.rsplit(":", 1)[0]
        if "/charts/" in ref:
            if not chart_matches(ref, directory):
                raise ValueError(f"Chart differs from the release download: {ref}")
        else:
            git_ref = "refs/heads/main" if version.startswith("sha-") else f"refs/tags/v{version}"
            run(
                "cosign",
                "verify",
                f"{repo}@{value}",
                "--certificate-identity",
                f"{SOURCE}/.github/workflows/publish.yml@{git_ref}",
                "--certificate-oidc-issuer",
                "https://token.actions.githubusercontent.com",
            )
            with TemporaryDirectory() as temp:
                for arch in ARCHES:
                    run(
                        "oras",
                        "cp",
                        "--to-oci-layout",
                        "--platform",
                        f"linux/{arch}",
                        f"{repo}@{value}",
                        f"{temp}:{arch}",
                    )
        print("Public:", ref)


def promote(version, directory):
    published = published_refs(version, directory)
    edge = version.startswith("sha-")
    channel = "edge" if edge else "alpha"
    if edge:
        head = run("gh", "api", "repos/burdick-dev/prism3d/commits/main", "--jq", ".sha")
        if version != f"sha-{head}":
            raise ValueError("A newer main commit superseded this edge build")
    else:
        tags = run("oras", "repo", "tags", f"{REGISTRY}/prism3d").splitlines()
        versions = [tag for tag in tags if ALPHA.fullmatch(f"v{tag}")]
        newest = max(versions, key=lambda tag: tuple(map(int, re.findall("[0-9]+", tag))))
        if version != newest:
            raise ValueError(f"Refusing to move alpha backwards from {newest}")
    for ref, value in published.items():
        if "/charts/" not in ref:
            run("oras", "tag", f"{ref.rsplit(':', 1)[0]}@{value}", channel)


def main():
    ref = os.environ["GITHUB_REF"]
    sha = os.environ["RELEASE_SHA"]
    version = version_for(ref, sha)
    operation = sys.argv[1]
    if operation == "plan":
        plan(ref, sha)
    elif operation == "bake":
        print(json.dumps(bake(version, sha, sys.argv[2])))
    elif operation == "verify":
        verify(version, Path(sys.argv[2]))
    else:
        if (
            os.environ.get("GHCR_PUBLISH") != "true"
            or os.environ.get("GITHUB_REPOSITORY") != "burdick-dev/prism3d"
        ):
            raise ValueError("Publishing is disabled")
        if operation == "assemble":
            assemble(version, sha, Path(sys.argv[2]))
        elif operation == "promote":
            promote(version, Path(sys.argv[2]))
        else:
            raise ValueError("Unknown publishing step")


if __name__ == "__main__":
    main()
