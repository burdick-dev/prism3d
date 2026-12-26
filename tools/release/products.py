"""Artifacts belonging to each release unit, shared by packaging, publication and release evidence."""

from dataclasses import dataclass

from tools.process import ToolError

OWNER = "prism3d-app"
REPOSITORY = f"{OWNER}/prism3d"
REGISTRY = f"ghcr.io/{OWNER}"
SOURCE = f"https://github.com/{REPOSITORY}"


@dataclass(frozen=True)
class Image:
    """One native Bake target, its published image name and its packaging variable."""

    unit: str
    target: str
    name: str
    variable: str

    @property
    def repository(self) -> str:
        return f"{REGISTRY}/{self.name}"

    def reference(self, version: str) -> str:
        return f"{self.repository}:{version}"


IMAGES = (
    Image("workshop", "prism3d", "prism3d", "PRINTER"),
    Image("filament", "filament", "prism3d-filament", "FILAMENT"),
    Image("workshop", "projects", "prism3d-projects", "PROJECTS"),
    Image("workshop", "prism3d-usb", "prism3d-usb", "USB"),
)
CHARTS = {"workshop": "prism3d", "filament": "filament", "postgres": "prism3d-postgres"}
ALL = frozenset(CHARTS)
APPLICATIONS = frozenset(image.unit for image in IMAGES)


def valid_selection(units: frozenset[str]) -> bool:
    """Evidence can name a shared chart alone, but a release must include an application."""
    return isinstance(units, frozenset) and units <= ALL and not units.isdisjoint(APPLICATIONS)


def require_known(units: frozenset[str]) -> None:
    if not units <= ALL:
        raise ToolError("Unknown release unit")


def images(units: frozenset[str]) -> list[Image]:
    require_known(units)
    return [image for image in IMAGES if image.unit in units]


def charts(units: frozenset[str]) -> tuple[str, ...]:
    require_known(units)
    return tuple(chart for unit, chart in CHARTS.items() if unit in units)


def bundles(units: frozenset[str]) -> tuple[str, ...]:
    """Each installable application ships a Compose bundle named for its chart."""
    require_known(units)
    return charts(units & APPLICATIONS)


def chart_reference(name: str, version: str) -> str:
    return f"{REGISTRY}/charts/{name}:{version}"


def references(version: str, units: frozenset[str]) -> list[str]:
    """List versioned OCI references, images first and then charts."""
    refs = [image.reference(version) for image in images(units)]
    refs.extend(chart_reference(name, version) for name in charts(units))
    return refs


def chart_archive(name: str, version: str) -> str:
    return f"{name}-{version}.tgz"


def compose_archive(name: str, version: str) -> str:
    return f"{name}-compose-{version}.tar.gz"


def archives(version: str, units: frozenset[str]) -> list[str]:
    """List the unit downloads in SHA256SUMS order, without release-wide metadata."""
    names = sorted(chart_archive(name, version) for name in charts(units))
    names.extend(sorted(compose_archive(name, version) for name in bundles(units)))
    return names
