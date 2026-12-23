"""Exercise shipped publications and the bare host's selection of one installed app."""

import json
from collections.abc import Mapping
from html.parser import HTMLParser
from pathlib import Path

from tools.process import ToolError, run

FILAMENT = "apps/filament/web"
PRINTERS = "apps/printers/web"
PRODUCTION = "apps/production/web"
HOST = ("bun", "run", "--filter", "@prism3d/host", "build")
SHARED_IMPORTS = {"lit": "./lit.js", "@prism3d/shared/runtime": "./runtime.js"}


class DocumentMap(HTMLParser):
    """Read the built document's import map and resource ordering."""

    def __init__(self, document: str) -> None:
        super().__init__()
        self._in_map = False
        self.raw = ""
        self.resources: list[str] = []
        self.feed(document)

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attributes = dict(attrs)
        self._in_map = tag == "script" and attributes.get("type") == "importmap"
        if self._in_map:
            self.resources.append("importmap")
        elif tag == "script" and attributes.get("type") == "module":
            self.resources.append("module")
        elif tag == "link" and attributes.get("rel") == "modulepreload":
            self.resources.append("modulepreload")

    def handle_endtag(self, tag: str) -> None:
        if tag == "script":
            self._in_map = False

    def handle_data(self, data: str) -> None:
        if self._in_map:
            self.raw += data


def published_imports(app: Path, host: Path) -> dict[str, str]:
    """Every declared tag keeps its own script and style in the build and through bare-host selection."""
    declared = json.loads((app / "manifest.json").read_text())
    built = json.loads((app / "dist/manifest.json").read_text())
    owner = declared["id"]
    tags = {element["tag"] for element in declared["elements"]}
    publications = {element["tag"]: element for element in built["elements"]}
    if tags != publications.keys():
        raise ToolError(f"{owner} did not emit its declared elements")

    expected = dict(SHARED_IMPORTS)
    for tag in tags:
        module = f"@prism3d/{owner}/{tag.removeprefix(f'{owner}-')}"
        script = f"elements/{tag}.js"
        stylesheet = f"elements/{tag}.css"
        if publications[tag] != {"tag": tag, "module": module, "script": script, "stylesheet": stylesheet}:
            raise ToolError(f"{owner} did not publish independent assets for {tag}")
        for path in (script, stylesheet):
            if not all((root / path).is_file() for root in (app / "dist", host)):
                raise ToolError(f"{owner} did not ship {path} through the bare host")
        expected[module] = f"./{script}"
    return expected


def verify_publications(app: Path, host: Path) -> None:
    expected = published_imports(app, host)
    document_map = DocumentMap((host / "index.html").read_text())
    if not document_map.resources or document_map.resources[0] != "importmap":
        raise ToolError("Bare host must emit its import map before module scripts or module preloads")
    if json.loads(document_map.raw)["imports"] != expected:
        raise ToolError(f"Bare host did not limit the import map to {app.parent.name} and shared modules")


def check_publications(fixture: Path, env: Mapping[str, str]) -> None:
    """Switch from Filament to its real consumer and reject a missing asset in that build."""
    host = fixture / "host/web/dist"
    verify_publications(fixture / FILAMENT, host)
    run(["bun", "run", "--cwd", PRODUCTION, "build"], cwd=fixture, env=env)
    run(HOST, cwd=fixture, env={**env, "PRISM3D_BARE_APP": "production"})
    verify_publications(fixture / PRODUCTION, host)
    run(["bun", "run", "--cwd", PRINTERS, "build"], cwd=fixture, env=env)
    selected = {**env, "PRISM3D_BARE_APP": "printers"}
    run(HOST, cwd=fixture, env=selected)
    verify_publications(fixture / PRINTERS, host)
    # Filament has already been built and Printers declares it in `uses`; neither is a reason to install it.
    if (host / "elements/filament-spool.js").exists():
        raise ToolError("Bare host installed Printers' Filament dependency")
    missing = "elements/printers-workshop.css"
    (fixture / PRINTERS / "dist" / missing).unlink()
    result = run(HOST, cwd=fixture, env=selected, capture=True, check=False)
    diagnostic = f"{result.stdout}\n{result.stderr}"
    if result.returncode == 0 or f"Missing published asset for printers: {missing}" not in diagnostic:
        raise ToolError(f"Bare host did not reject Printers' missing stylesheet: {diagnostic}")
    print("Rejected: missing asset from the selected app")
