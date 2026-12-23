"""Prove each Lit build gate rejects a broken copy of the sample app.

The gates run in a disposable copy of the web workspace, never in the checkout.

    python3 -m tools.ci.lit_build
"""

import json
import os
import shutil
import sys
import tempfile
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from pathlib import Path

from tools.ci.lit_publications import check_publications
from tools.process import ROOT, ToolError, exit_status, run

WORKSPACE = (
    ".gitignore",
    "package.json",
    "bun.lock",
    "biome.json",
    # Biome loads local plugins even when their file filters don't match the sample.
    "tools/ci/biome",
    "apps/sample/web",
    "host/web",
    "shared/web",
)
# The shared stylesheet also imports the legacy token values.
STYLES = ("web/src/tokens.css",)
SOURCE = "apps/sample/web/src"
RECORD = f"{SOURCE}/elements/record/record.ts"
STYLE = f"{SOURCE}/elements/record/record.css"
MANIFEST = "apps/sample/web/manifest.json"
CONFIG = "shared/web/app.config.ts"
EXTERNAL = 'external: ["lit", ...Object.keys(hostLitPaths), "@prism3d/shared/runtime"]'
PROBE = f"{SOURCE}/probe.ts"
BUILD = ("bun", "run", "build:bare")
APP_BUILD = ("bun", "run", "--cwd", "apps/sample/web", "vite", "build")


class StaleGateError(ToolError):
    """A gate's edit no longer applies, so the gate would pass or fail for the wrong reason."""

    def __init__(self, path: str, text: str) -> None:
        super().__init__(f"{path} no longer contains {text!r}; update the Lit build gate that edits it")
        self.path, self.text = path, text


@dataclass(frozen=True)
class Gate:
    """One broken workspace: the files to write, a command that must still pass, and the one that must fail."""

    label: str
    files: Mapping[str, str]
    command: Sequence[str] = BUILD
    still_passes: Sequence[str] = field(default=())


def edited(path: str, text: str, old: str, new: str) -> str:
    """Replace the one place a gate breaks. A source that has moved on is an error, not a silent no-op."""
    if text.count(old) != 1:
        raise StaleGateError(path, old)
    return text.replace(old, new)


def gates(record: str, manifest: str, config: str) -> list[Gate]:
    """Build every broken workspace from the sample's element, manifest and Vite settings."""
    sibling = f"{SOURCE}/elements/sibling/probe.ts"
    twice = json.loads(manifest)
    twice["elements"] += twice["elements"]
    bad_route = json.loads(manifest)
    bad_route["routes"][0]["element"] = "sample-unpublished"
    bad_sidebar = json.loads(manifest)
    bad_sidebar["sidebar"][0]["path"] = "/unpublished"
    bad_dependency = json.loads(manifest)
    bad_dependency["uses"] = ["sample"]
    # Type-only re-exports would disappear from Vite's output and must still be rejected.
    private_field = {sibling: "export type PrivateField = string;\n"}
    return [
        Gate(
            "cross-app import",
            {
                "apps/sibling/web/src/probe.ts": "export type PrivateRecord = string;\n",
                PROBE: 'export type { PrivateRecord } from "../../../sibling/web/src/probe";\n',
            },
        ),
        Gate(
            "app import from the release host",
            {
                "host/web/src/probe.ts": "export type PrivateFrame = string;\n",
                PROBE: 'export type { PrivateFrame } from "../../../../host/web/src/probe";\n',
            },
        ),
        Gate(
            "another element private source import",
            {
                **private_field,
                f"{SOURCE}/elements/record/probe.ts": 'export type { PrivateField } from "../sibling/probe";\n',
            },
        ),
        Gate(
            "direct page import of an element",
            {**private_field, PROBE: 'export type { PrivateField } from "./elements/sibling/probe";\n'},
        ),
        # The private method stays in use, so only the template analyzer rejects the binding.
        Gate(
            "noncallable Lit template handler",
            {RECORD: edited(RECORD, record, "@click=${this.select}", "@click=${[123, this.select]}")},
            still_passes=("bunx", "tsc", "-p", "shared/web"),
        ),
        Gate(
            "tag with the wrong app prefix",
            {MANIFEST: edited(MANIFEST, manifest, '"tag": "sample-record"', '"tag": "wrong-record"')},
        ),
        Gate("duplicate published tag", {MANIFEST: json.dumps(twice)}),
        Gate("unpublished route element", {MANIFEST: json.dumps(bad_route)}),
        Gate("undeclared sidebar route", {MANIFEST: json.dumps(bad_sidebar)}),
        Gate("self dependency", {MANIFEST: json.dumps(bad_dependency)}),
        Gate("missing published stylesheet", {RECORD: edited(RECORD, record, 'import "./record.css";', "")}),
        Gate("unscoped selector list", {STYLE: "sample-record > p, button { color: red; }\n"}, command=APP_BUILD),
        Gate(
            "broad descendant under the element tag",
            {STYLE: "sample-record button { color: red; }\n"},
            command=APP_BUILD,
        ),
        Gate("selector escapes to a sibling", {STYLE: "sample-record + p { color: red; }\n"}, command=APP_BUILD),
        Gate(
            "global CSS rule",
            {STYLE: 'sample-record { color: red; } @font-face {font-family: fixture; src: local("fixture");}\n'},
            command=APP_BUILD,
        ),
        Gate(
            "stylesheet outside the publication",
            {
                RECORD: edited(
                    RECORD,
                    record,
                    "private select() {",
                    'private select() {\n    void import("./unpublished.css");',
                ),
                f"{SOURCE}/elements/record/unpublished.css": "sample-record { color: red; }\n",
            },
            command=APP_BUILD,
        ),
        Gate(
            "missing published constructor export",
            {RECORD: edited(RECORD, record, "export { SampleRecord as element };", "export { SampleRecord };")},
            command=APP_BUILD,
        ),
        Gate(
            "bundled copy of Lit",
            {
                CONFIG: edited(
                    CONFIG,
                    config,
                    EXTERNAL,
                    'external: [...Object.keys(hostLitPaths), "@prism3d/shared/runtime"]',
                )
            },
        ),
        Gate(
            "bundled copy of the runtime",
            {CONFIG: edited(CONFIG, config, EXTERNAL, 'external: ["lit", ...Object.keys(hostLitPaths)]')},
            command=APP_BUILD,
        ),
        Gate(
            "unsupported Lit subpath",
            {
                RECORD: 'import { classMap } from "lit/directives/class-map.js";\n'
                + edited(
                    RECORD,
                    record,
                    "Loading record…",
                    "<span class=${classMap({ loading: true })}>Loading record…</span>",
                ),
            },
            command=APP_BUILD,
        ),
        Gate("TypeScript type mismatch", {PROBE: "export const wrongType: string = 42;\n"}),
        Gate(
            "Biome formatting violation",
            {PROBE: "export const badSpacing      = 42;\n"},
            command=("bunx", "biome", "ci", "--error-on-warnings", PROBE),
        ),
    ]


def copy_workspace(source: Path, fixture: Path) -> None:
    """Copy the web workspace without installed packages or build output."""
    skipped = shutil.ignore_patterns("node_modules", "dist")
    for name in (*WORKSPACE, *STYLES):
        target = fixture / name
        target.parent.mkdir(parents=True, exist_ok=True)
        if (source / name).is_dir():
            shutil.copytree(source / name, target, ignore=skipped)
        else:
            shutil.copyfile(source / name, target)


def check_gate(gate: Gate, fixture: Path, env: Mapping[str, str]) -> None:
    """Break the workspace, require the gate's command to fail, and put the workspace back."""
    before = {name: (fixture / name).read_text() if (fixture / name).exists() else None for name in gate.files}
    try:
        for name, text in gate.files.items():
            (fixture / name).parent.mkdir(parents=True, exist_ok=True)
            (fixture / name).write_text(text)
        if gate.still_passes:
            run(gate.still_passes, cwd=fixture, env=env, capture=True)
        if run(gate.command, cwd=fixture, env=env, capture=True, check=False).returncode == 0:
            raise ToolError(f"Unexpected pass: {gate.label}")
    finally:
        for name, original in before.items():
            if original is None:
                (fixture / name).unlink()
            else:
                (fixture / name).write_text(original)
    print(f"Rejected: {gate.label}")


def check(source: Path = ROOT) -> None:
    """Build the copied workspace, reject each broken one, then build it again unbroken."""
    env = {**os.environ, "CI": "1", "NO_COLOR": "1"}
    broken = gates(*((source / name).read_text() for name in (RECORD, MANIFEST, CONFIG)))
    with tempfile.TemporaryDirectory() as directory:
        fixture = Path(directory)
        copy_workspace(source, fixture)
        # Biome reads .gitignore only inside a repository.
        run(["git", "init", "-q"], cwd=fixture)
        run(["bun", "install", "--frozen-lockfile"], cwd=fixture, env=env)
        run(BUILD, cwd=fixture, env=env)
        run(["bunx", "biome", "ci", "--error-on-warnings", "apps", "host", "shared"], cwd=fixture, env=env)
        for gate in broken:
            check_gate(gate, fixture, env)
        run(BUILD, cwd=fixture, env=env)
        check_publications(fixture, env)


def main(argv: Sequence[str]) -> int:
    """Return the exit status for the command line."""
    if argv:
        print("Usage: python3 -m tools.ci.lit_build", file=sys.stderr)
        return 2
    return exit_status(check)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
