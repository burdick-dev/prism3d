"""Stage the alpha release downloads locally. This never builds an image or publishes anything."""

import enum
import hashlib
import json
import os
import re
import shutil
import sys
import tarfile
import tempfile
from collections.abc import Mapping, Sequence, Set
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from tools import process
from tools.process import ToolError
from tools.release import products
from tools.release.calver import alpha_key
from tools.release.products import ALL

REGISTRY = products.REGISTRY
SOURCE = products.SOURCE
KUBERNETES = "1.33.0"
SITE = "publicUrl=https://check.invalid,existingSecret=check-auth"


class Reason(enum.Enum):
    """Why packaging stopped."""

    USAGE = "usage: python3 -m tools.release.package_alpha VERSION OUT_DIR [INPUT_ROOT]"
    NOT_AN_ALPHA_VERSION = "expected a calendar alpha version such as 2026.12.0-alpha.1"
    INVALID_SELECTION = "expected known release units including at least one application"
    MISSING_CHART = "missing selected chart"
    WRONG_YQ = "requires mikefarah/yq v4"
    UNSAFE_OUTPUT = "expected a private output directory"
    OUTPUT_NOT_EMPTY = "output directory must be empty"
    UNSAFE_INPUT = "missing or unsafe packaging input"
    MISSING_ARCHIVE = "expected chart"
    INVALID_ARCHIVE = "Compose archive differs from the staged bundle"
    INVALID_COMPOSE = "invalid Compose bundle"


class PackagingError(ToolError):
    """Packaging stopped. Tests and callers read the reason, not the text."""

    def __init__(self, reason: Reason, subject: str = "") -> None:
        super().__init__(f"package-alpha: {reason.value}" + (f": {subject}" if subject else ""))
        self.reason = reason
        self.subject = subject


class Problem(enum.Enum):
    """What makes a rendered Compose bundle unfit to download."""

    BUILDS_AN_IMAGE = enum.auto()
    HAS_NO_IMAGE = enum.auto()
    PUBLISHES_FROM_THE_WRONG_SERVICE = enum.auto()
    PUBLISHES_BEYOND_THIS_MACHINE = enum.auto()
    MOUNTS_A_FILE_OUTSIDE_THE_BUNDLE = enum.auto()


@dataclass(frozen=True)
class Chart:
    """A Helm chart to stage: its published name, its folder, check values and extra files."""

    name: str
    source: str
    values: str
    files: tuple[str, ...]
    images: Mapping[str, str]


@dataclass(frozen=True)
class Bundle:
    """A Compose download: the product, its base file and every file it carries."""

    product: str
    base: str
    files: tuple[str, ...]
    edits: Mapping[str, str]


CHARTS = (
    Chart(
        "prism3d",
        "prism3d",
        f"{SITE},settingsKeySecret=check-settings",
        (
            "values.schema.json",
            "Caddyfile",
            "health.yaml",
            "templates/_health.tpl",
            "templates/_helpers.tpl",
            "templates/clip-storage.yaml",
            "templates/proxy.yaml",
            "templates/workshop.yaml",
        ),
        {"image": "PRINTER", "projects.image": "PROJECTS"},
    ),
    Chart(
        "filament",
        "filament",
        SITE,
        ("values.schema.json", "Caddyfile", "templates/deployment.yaml", "templates/proxy.yaml"),
        {"image": "FILAMENT"},
    ),
    Chart("prism3d-postgres", "postgres", "database=prism3d,existingSecret=check-db", ("templates/database.yaml",), {}),
)

BUNDLES = (
    Bundle(
        "prism3d",
        "compose.yaml",
        (
            "compose.yaml",
            "deploy/compose/external-db.yaml",
            "deploy/compose/managed-clips.yaml",
            "deploy/compose/no-projects.yaml",
            "deploy/compose/no-searxng.yaml",
            "deploy/compose/no-workflow.yaml",
            "deploy/compose/postgres.yaml",
            "deploy/compose/project-s3.yaml",
            "deploy/compose/tailscale.yaml",
            "deploy/compose/telemetry.yaml",
            "deploy/compose/usb-camera.yaml",
            "deploy/charts/prism3d/Caddyfile",
            "deploy/charts/prism3d/health.yaml",
            "deploy/container/searxng.template.yml",
        ),
        {
            "compose.yaml": (
                "del(.services.prism3d.build, .services.workshop-schema.build, .services.projects.build) |"
                " .services.prism3d.image = strenv(PRINTER) | .services.workshop-schema.image = strenv(PRINTER) |"
                " .services.projects.image = strenv(PROJECTS)"
            ),
            "deploy/compose/usb-camera.yaml": "del(.services.prism3d.build) | .services.prism3d.image = strenv(USB)",
        },
    ),
    Bundle(
        "filament",
        "compose.filament.yaml",
        (
            "compose.filament.yaml",
            "deploy/compose/filament.external-db.yaml",
            "deploy/compose/filament.postgres.yaml",
            "deploy/charts/filament/Caddyfile",
        ),
        {"compose.filament.yaml": "del(.services.filament.build) | .services.filament.image = strenv(FILAMENT)"},
    ),
)

# Compose renders with these and nothing from the packager's own environment.
CHECK_VALUES = {
    "DOCKER_HOST": "unix:///nonexistent",
    "PRISM3D_SESSION_KEY": "check-workshop",
    "FILAMENT_STANDALONE_SESSION_KEY": "check-filament",
    "PRISM3D_DATABASE_URL": "postgres://check.invalid/workshop",
    "PRISM3D_MACHINES_DATABASE_URL": "postgres://check.invalid/workshop-machines",
    "PRISM3D_FILAMENT_DATABASE_URL": "postgres://check.invalid/workshop-filament",
    "PRISM3D_PRODUCTION_DATABASE_URL": "postgres://check.invalid/workshop-production",
    "PRISM3D_HOST_GRANT_HISTORY": "03b03b86-d6cd-494b-a78a-9351b53ac48e",
    "PRISM3D_PROJECTS_DATABASE_URL": "postgres://check.invalid/workshop-projects",
    "PRISM3D_STORAGE_DATABASE_URL": "postgres://check.invalid/workshop-storage",
    "FILAMENT_STANDALONE_HOST_DATABASE_URL": "postgres://check.invalid/filament-host",
    "USB_CAMERA_DEVICE": "/dev/video0",
    "USB_CAMERA_GID": "44",
    "PRISM3D_OTLP_HOST": "check.invalid",
    "PROJECT_STORAGE_S3_DIR": "/disposable/s3-slots",
}


def parse_version(text: str) -> str:
    """Accept the same bare YYYY.M.R-alpha.N version the publisher passes to Helm."""
    if alpha_key(text) is None:
        raise PackagingError(Reason.NOT_AN_ALPHA_VERSION)
    return text


def images(version: str, units: frozenset[str] = ALL) -> dict[str, str]:
    """Return the published image each staged file must name."""
    return {image.variable: image.reference(version) for image in products.images(units)}


def overlays(bundle: Bundle) -> list[str]:
    """List the Compose files a person adds to the base, each of which is rendered with it."""
    return [name for name in bundle.files if name.startswith("deploy/compose/")]


def port_problems(service: Mapping[str, Any], is_entry: bool) -> list[Problem]:
    """Only the entry service may publish a port, and only on this machine."""
    ports = service.get("ports")
    problems = []
    if ports is not None and not is_entry:
        problems.append(Problem.PUBLISHES_FROM_THE_WRONG_SERVICE)
    if any(port.get("host_ip") != "127.0.0.1" for port in ports or ()):
        problems.append(Problem.PUBLISHES_BEYOND_THIS_MACHINE)
    return problems


def service_problems(service: Mapping[str, Any], is_entry: bool, bundled: Set[str]) -> list[Problem]:
    """Find what makes one rendered service unfit to download."""
    problems = []
    if service.get("build") is not None:
        problems.append(Problem.BUILDS_AN_IMAGE)
    if service.get("image") is None:
        problems.append(Problem.HAS_NO_IMAGE)
    problems += port_problems(service, is_entry)
    outside = [v for v in service.get("volumes") or () if v.get("type") == "bind" and v.get("source") not in bundled]
    return problems + [Problem.MOUNTS_A_FILE_OUTSIDE_THE_BUNDLE] * len(outside)


def compose_problems(config: Mapping[str, Any], directory: Path, files: Sequence[str]) -> list[tuple[Problem, str]]:
    """Find what makes a rendered Compose configuration unfit to download, by service."""
    services: Mapping[str, Mapping[str, Any]] = config["services"]
    bundled = {f"{directory}/{name}" for name in files}
    entry = "tailscale" if "tailscale" in services else "proxy"
    problems = [
        (problem, name)
        for name, service in services.items()
        for problem in service_problems(service, name == entry, bundled)
    ]
    if services.get(entry, {}).get("ports") is None:
        problems.append((Problem.PUBLISHES_FROM_THE_WRONG_SERVICE, entry))
    return problems


def checksum_lines(archives: Sequence[Path]) -> str:
    """Return SHA256SUMS: charts first, then Compose downloads, each sorted by name."""
    ordered = sorted((path for path in archives if path.name.endswith(".tgz")), key=lambda path: path.name)
    ordered += sorted((path for path in archives if path.name.endswith(".tar.gz")), key=lambda path: path.name)
    return "".join(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n" for path in ordered)


def stage_files(source: Path, destination: Path, files: Sequence[str]) -> None:
    """Copy individual files, never a checkout directory, local override or symlink."""
    for name in files:
        path = source / name
        if not path.is_file() or path.stat().st_size == 0 or Path(os.path.realpath(path)) != path:
            raise PackagingError(Reason.UNSAFE_INPUT, str(path))
        target = destination / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)
        target.chmod(0o644)


def edit_yaml(path: Path, expression: str, env: Mapping[str, str]) -> None:
    """Apply a yq expression to a staged file in place."""
    process.run(["yq", "-i", expression, path], env=env)


def package_chart(chart: Chart, version: str, root: Path, work: Path, dist: Path, env: Mapping[str, str]) -> None:
    """Stage one chart, point it at the published images, package it and render the archive."""
    staged = work / chart.name
    archive = dist / products.chart_archive(chart.name, version)
    stage_files(root / "deploy" / "charts" / chart.source, staged, ("Chart.yaml", "values.yaml", *chart.files))
    edit_yaml(staged / "Chart.yaml", f'.annotations."org.opencontainers.image.source" = "{SOURCE}"', env)
    if chart.images:
        edit_yaml(
            staged / "values.yaml", " | ".join(f".{key} = strenv({name})" for key, name in chart.images.items()), env
        )
    process.run(
        ["helm", "package", staged, "--version", version, "--app-version", version, "--destination", dist], env=env
    )
    if not archive.is_file():
        raise PackagingError(Reason.MISSING_ARCHIVE, str(archive))
    # Supply only site-specific values; exercise the image defaults from the archive.
    process.run(["helm", "lint", archive, "--kube-version", KUBERNETES, "--set", chart.values], env=env)
    process.output(["helm", "template", "check", archive, "--kube-version", KUBERNETES, "--set", chart.values], env=env)


def render_compose(directory: Path, files: Sequence[str]) -> dict[str, Any]:
    """Render Compose files in isolation and return the configuration as parsed JSON."""
    env = {"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], **CHECK_VALUES}
    command = ["docker", "compose", "--env-file", "/dev/null", "-p", "check"]
    for name in files:
        command += ["-f", str(directory / name)]
    rendered: dict[str, Any] = json.loads(process.output([*command, "config", "--format", "json"], env=env))
    return rendered


def check_compose(directory: Path, bundle: Bundle, overlay: str | None) -> None:
    """Refuse a bundle whose rendered configuration builds, exposes or mounts more than it should."""
    files = [bundle.base]
    if overlay == "deploy/compose/managed-clips.yaml":
        # Projects must relinquish Storage before the Workshop can own the clip volume.
        files.append("deploy/compose/no-projects.yaml")
    if overlay is not None:
        files.append(overlay)
    try:
        problems = compose_problems(render_compose(directory, files), directory, bundle.files)
    except ToolError as error:
        raise PackagingError(Reason.INVALID_COMPOSE, " ".join(files)) from error
    if problems:
        found = ", ".join(f"{name}: {problem.name}" for problem, name in problems)
        raise PackagingError(Reason.INVALID_COMPOSE, f"{' '.join(files)} ({found})")


def archive_bundle(stage: Path, files: Sequence[str], archive: Path) -> None:
    """Write the download with only the listed files, owned by nobody on the packager's machine."""

    def anonymous(member: tarfile.TarInfo) -> tarfile.TarInfo:
        member.uid = member.gid = 0
        member.uname = member.gname = ""
        return member

    with tarfile.open(archive, "w:gz", format=tarfile.GNU_FORMAT) as tar:
        for name in files:
            tar.add(stage / name, arcname=name, recursive=False, filter=anonymous)


def member_matches(tar: tarfile.TarFile, member: tarfile.TarInfo, staged: Path) -> bool:
    if member.type != tarfile.REGTYPE or member.size != staged.stat().st_size:
        return False
    content = tar.extractfile(member)
    if content is None:
        return False
    with content:
        return content.read() == staged.read_bytes()


def verify_bundle_archive(stage: Path, files: Sequence[str], archive: Path) -> None:
    """Verify the download contains the checked files, without extracting to disk."""
    try:
        with tarfile.open(archive, "r:gz") as tar:
            members = tar.getmembers()
            if [member.name for member in members] != list(files):
                raise PackagingError(Reason.INVALID_ARCHIVE, str(archive))
            for name, member in zip(files, members, strict=True):
                if not member_matches(tar, member, stage / name):
                    raise PackagingError(Reason.INVALID_ARCHIVE, name)
    except (OSError, EOFError, tarfile.TarError) as error:
        raise PackagingError(Reason.INVALID_ARCHIVE, str(archive)) from error


def package_compose(bundle: Bundle, version: str, root: Path, work: Path, dist: Path, env: Mapping[str, str]) -> None:
    """Stage one Compose download, point it at the published images, archive it and render it."""
    stage = work / f"{bundle.product}-compose"
    archive = dist / products.compose_archive(bundle.product, version)
    stage_files(root, stage, bundle.files)
    for name, expression in bundle.edits.items():
        edit_yaml(stage / name, expression, env)
    # Render in isolation. Never serialize Compose's expanded configuration into a download.
    check_compose(stage, bundle, None)
    for overlay in overlays(bundle):
        check_compose(stage, bundle, overlay)
    archive_bundle(stage, bundle.files, archive)
    verify_bundle_archive(stage, bundle.files, archive)


def private_output(text: str) -> Path:
    """Create or accept an empty directory that is not a symlink, and keep it to this user."""
    if not text or Path(os.path.normpath(Path(text).absolute())).is_symlink():
        raise PackagingError(Reason.UNSAFE_OUTPUT)
    Path(text).mkdir(parents=True, exist_ok=True)
    out = Path(os.path.realpath(text))
    if any(out.iterdir()):
        raise PackagingError(Reason.OUTPUT_NOT_EMPTY, str(out))
    out.chmod(0o700)
    return out


def selection(root: Path, units: frozenset[str]) -> tuple[list[Chart], list[Bundle]]:
    if not products.valid_selection(units):
        raise PackagingError(Reason.INVALID_SELECTION)
    charts = [chart for chart in CHARTS if chart.name in products.charts(units)]
    bundles = [bundle for bundle in BUNDLES if bundle.product in products.bundles(units)]
    for chart in charts:
        path = root / "deploy" / "charts" / chart.source / "Chart.yaml"
        if not path.is_file():
            raise PackagingError(Reason.MISSING_CHART, str(path))
    return charts, bundles


def package(version_text: str, out_text: str, root_text: str = ".", units: frozenset[str] = ALL) -> None:
    """Stage only the selected charts and Compose downloads into an empty output directory."""
    version = parse_version(version_text)
    root = Path(os.path.realpath(root_text))
    charts, bundles = selection(root, units)
    if not re.search(r"mikefarah.*yq.*version v4\.", process.output(["yq", "--version"])):
        raise PackagingError(Reason.WRONG_YQ)
    env = {**os.environ, "LC_ALL": "C", "KUBECONFIG": "/dev/null", "COPYFILE_DISABLE": "1", **images(version, units)}
    env.pop("TAR_OPTIONS", None)
    previous = os.umask(0o077)
    try:
        out = private_output(out_text)
        with tempfile.TemporaryDirectory(prefix=".stage.", dir=out) as stage:
            work = Path(stage)
            dist = work / "dist"
            dist.mkdir()
            for chart in charts:
                package_chart(chart, version, root, work, dist, env)
            for bundle in bundles:
                package_compose(bundle, version, root, work, dist, env)
            archives = [dist / name for name in products.archives(version, units)]
            checksums = dist / "SHA256SUMS"
            checksums.write_text(checksum_lines(archives))
            for path in [*archives, checksums]:
                path.rename(out / path.name)
    finally:
        os.umask(previous)


def main(argv: Sequence[str]) -> int:
    """Take VERSION OUT_DIR [INPUT_ROOT] and report a refusal as one line."""

    def task() -> None:
        if len(argv) not in (2, 3):
            raise PackagingError(Reason.USAGE)
        package(argv[0], argv[1], argv[2] if len(argv) == 3 else ".")

    return process.exit_status(task)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
