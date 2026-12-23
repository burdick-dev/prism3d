"""Exercise independently built app artifacts and the bare host's selection of one installed app."""

import json
from collections.abc import Mapping
from html.parser import HTMLParser
from pathlib import Path

from tools.process import ToolError, run

PROBE = "probe"
ELEMENTS = ("probe-card", "probe-palette")
SAMPLE = "apps/sample/web"
HOST = ("bun", "run", "--filter", "@prism3d/host", "build")

CONFIG = """import { defineConfig } from "vite";
import { elementApp } from "../../../shared/web/app.config.ts";
import manifest from "./manifest.json" with { type: "json" };

export default defineConfig(elementApp(import.meta.dirname, manifest));
"""
ENTRY = """import {{ LitElement, html }} from "lit";
import "./{job}.css";

class FixtureElement extends LitElement {{
  protected override createRenderRoot() {{ return this; }}
  protected override render() {{ return html`<p>Build fixture</p>`; }}
}}

export {{ FixtureElement as element }};
"""

LIT_IMPORTS = """import { AsyncDirective, directive, PartType } from "lit/async-directive.js";
import { repeat } from "lit/directives/repeat.js";
"""
LIT_EXPORTS = "\nexport const hostLit = { AsyncDirective, directive, PartType, repeat };\n"

# Bun does not read HTML import maps. Resolve the built probe's Lit imports against the
# parsed map, leaving the built host wrapper external so both imports see the same module.
VERIFY_LIT = """
import { fileURLToPath, pathToFileURL } from "node:url";
import { GlobalRegistrator } from "@happy-dom/global-registrator";

const imports = JSON.parse(process.env.PROBE_IMPORTS);
const root = pathToFileURL(`${process.cwd()}/../../host/web/dist/`);
const mapped = (id) => {
  if (!Object.hasOwn(imports, id)) throw new Error(`No import map entry for ${id}`);
  return new URL(imports[id], root);
};

GlobalRegistrator.register();
const { outputs: [artifact] } = await Bun.build({
  entrypoints: [fileURLToPath(mapped("@prism3d/probe/card"))],
  target: "bun",
  plugins: [{
    name: "fixture-import-map",
    setup(build) {
      build.onResolve({ filter: /^lit(?:\\/|$)/ }, ({ path }) => ({ path: mapped(path).href, external: true }));
    },
  }],
});
const host = await import(mapped("lit").href);
const probe = await import(`data:text/javascript;base64,${Buffer.from(await artifact.text()).toString("base64")}`);
if (Object.getPrototypeOf(probe.element) !== host.LitElement) throw new Error("Probe did not use the host Lit class");
for (const name of ["AsyncDirective", "directive", "PartType", "repeat"]) {
  if (!Object.hasOwn(host, name) || probe.hostLit[name] !== host[name]) {
    throw new Error(`Probe did not use the host Lit export ${name}`);
  }
}
await GlobalRegistrator.unregister();
"""


class DocumentMap(HTMLParser):
    """Read the built document's import map as data."""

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


def write_probe(root: Path) -> None:
    """Supply a second app with two elements without adding anything to the shipping workspace."""
    root.mkdir(parents=True)
    (root / "vite.config.ts").write_text(CONFIG)
    manifest = {
        "id": PROBE,
        "elements": [{"tag": tag} for tag in ELEMENTS],
        "routes": [{"path": "/probe", "element": ELEMENTS[0]}],
        "sidebar": [{"path": "/probe", "label": "Probe"}],
        "settingsSections": ["probe-behavior"],
        "uses": ["sample", "not-installed"],
    }
    (root / "manifest.json").write_text(json.dumps(manifest))
    for tag in ELEMENTS:
        job = tag.removeprefix(f"{PROBE}-")
        folder = root / "src/elements" / job
        folder.mkdir(parents=True)
        entry = ENTRY.format(job=job)
        if tag == ELEMENTS[0]:
            entry = LIT_IMPORTS + entry + LIT_EXPORTS
        (folder / f"{job}.ts").write_text(entry)
        (folder / f"{job}.css").write_text(
            f"{tag} > p {{ color: var(--ink); }}\n"
            f"@media (min-width: 12rem) {{ {tag} .{tag}-note {{ color: var(--muted); }} }}\n"
        )


def verify_output(root: Path) -> None:
    """Every advertised element resolves to its own existing JS entry and CSS asset."""
    manifest = json.loads((root / "manifest.json").read_text())
    publications = {element["tag"]: element for element in manifest["elements"]}
    if set(publications) != set(ELEMENTS):
        raise ToolError("Second app did not publish both fixture elements")
    for tag, publication in publications.items():
        for key, extension in (("script", "js"), ("stylesheet", "css")):
            expected = f"elements/{tag}.{extension}"
            if publication[key] != expected or not (root / expected).is_file():
                raise ToolError(f"Second app did not emit its advertised {key} for {tag}")


def verify_host(root: Path) -> dict[str, str]:
    """Selecting the probe app must not install the sample or any dependency."""
    document_map = DocumentMap((root / "index.html").read_text())
    imports: dict[str, str] = json.loads(document_map.raw)["imports"]
    expected = {
        "lit": "./lit.js",
        "@prism3d/shared/runtime": "./runtime.js",
        "@prism3d/probe/card": "./elements/probe-card.js",
        "@prism3d/probe/palette": "./elements/probe-palette.js",
    }
    if imports != expected or (root / "elements/sample-record.js").exists():
        raise ToolError("Bare host did not limit its document and assets to the selected app")
    if not document_map.resources or document_map.resources[0] != "importmap":
        raise ToolError("Bare host must emit its import map before module scripts or module preloads")
    return imports


def check_publications(fixture: Path, env: Mapping[str, str]) -> None:
    """Build the probe from the shared config and verify its artifacts with and without a required file."""
    root = fixture / "apps/probe/web"
    write_probe(root)
    # Reuse the frozen package installation, not the sample's sources or build output.
    (root / "node_modules").symlink_to(fixture / SAMPLE / "node_modules", target_is_directory=True)
    build = ["bun", "run", "--cwd", str(root), "vite", "build"]
    run(build, cwd=fixture, env=env)
    verify_output(root / "dist")
    selected = {**env, "PRISM3D_BARE_APP": PROBE}
    run(HOST, cwd=fixture, env=selected)
    imports = verify_host(fixture / "host/web/dist")
    run(
        ["bun", "-e", VERIFY_LIT],
        cwd=fixture / "shared/web",
        env={**env, "PROBE_IMPORTS": json.dumps(imports)},
        capture=True,
    )
    (root / "dist/elements/probe-palette.css").unlink()
    if run(HOST, cwd=fixture, env=selected, capture=True, check=False).returncode == 0:
        raise ToolError("Bare host accepted a manifest with a missing published stylesheet")
    print("Rejected: missing asset from the selected app")

    # Run Vite alone, so the source import check cannot stand in for the emitted-chunk check.
    # Import a helper without CSS, so the stylesheet-count gate does not reject it first.
    card = root / "src/elements/card/card.ts"
    (root / "src/elements/palette/label.ts").write_text("export function label() { return document.title; }\n")
    card.write_text(
        'import { label } from "../palette/label";\n'
        + card.read_text().replace("<p>Build fixture</p>", "<p>${label()}</p>")
    )
    if run(build, cwd=fixture, env=env, capture=True, check=False).returncode == 0:
        raise ToolError("Vite accepted a chunk that eagerly loads another element")
    print("Rejected: a chunk eagerly loads another element")
