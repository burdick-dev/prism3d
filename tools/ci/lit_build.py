"""Prove the Lit build gates reject broken copies of shipped app code.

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

from tools.ci.lit_publications import FILAMENT, HOST, check_publications
from tools.process import ROOT, ToolError, exit_status, run

WORKSPACE = (
    ".gitignore",
    "package.json",
    "bun.lock",
    "site/package.json",
    "biome.json",
    # Biome loads local plugins even when their file filters don't match the copied apps.
    "tools/ci/biome",
    "host/web",
    "shared/web",
)
SOURCE = f"{FILAMENT}/src"
SPOOL_DIR = f"{SOURCE}/elements/spool"
SPOOL = f"{SPOOL_DIR}/spool.ts"
STYLE = f"{SPOOL_DIR}/spool.css"
MANIFEST = f"{FILAMENT}/manifest.json"
CONFIG = "shared/web/app.config.ts"
EXTERNAL = 'external: ["lit", ...Object.keys(hostLitPaths), "@prism3d/shared/runtime"]'
PROBE = f"{SOURCE}/probe.ts"
ELEMENT_CHECKS = ("bun", "run", "check:elements")
APP_BUILD = ("bun", "run", "--cwd", FILAMENT, "build")
TSC = ("bunx", "tsc", "-p", "shared/web")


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
    command: Sequence[str] = APP_BUILD
    still_passes: Sequence[str] = field(default=())
    diagnostic: str = ""


def edited(path: str, text: str, old: str, new: str) -> str:
    """Replace the one place a gate breaks. A source that has moved on is an error, not a silent no-op."""
    if text.count(old) != 1:
        raise StaleGateError(path, old)
    return text.replace(old, new)


def source_gates(spool: str) -> list[Gate]:
    """Distinguish source, type and template checks from Vite's emitted-artifact checks."""
    # Type-only re-exports would disappear from Vite's output and must still be rejected.
    return [
        Gate(
            "cross-app import",
            {PROBE: 'export type { CameraAction } from "../../../printers/web/src/camera/types";\n'},
            command=ELEMENT_CHECKS,
            still_passes=TSC,
            diagnostic="error no-cross-app-imports",
        ),
        Gate(
            "app import from the release host",
            {
                "host/web/src/probe.ts": "export type PrivateFrame = string;\n",
                PROBE: 'export type { PrivateFrame } from "../../../../host/web/src/probe";\n',
            },
            command=ELEMENT_CHECKS,
            diagnostic="error no-app-dependency-on-release-host",
        ),
        Gate(
            "release entry bypassing an app publication",
            {"host/web/workshop/probe.ts": 'import "../../../apps/filament/web/src/elements/spool/spool";\n'},
            command=ELEMENT_CHECKS,
            diagnostic="error no-app-imports-from-host-or-shared",
        ),
        Gate(
            "React import from a release entry",
            {"host/web/projects/probe.ts": 'import "react";\n'},
            command=ELEMENT_CHECKS,
            diagnostic="error no-react-framework",
        ),
        Gate(
            "another element private source import",
            {
                f"{SPOOL_DIR}/probe.ts": 'export type { PrivateField } from "../catalog/probe";\n',
                f"{SOURCE}/elements/catalog/probe.ts": "export type PrivateField = string;\n",
            },
            command=ELEMENT_CHECKS,
            diagnostic="error no-element-internals",
        ),
        Gate(
            "direct page import of an element",
            {PROBE: 'export type { element } from "./elements/spool/spool";\n'},
            command=ELEMENT_CHECKS,
            diagnostic="error place-elements-through-the-manifest",
        ),
        # The private method stays in use, so only the template analyzer rejects the binding.
        Gate(
            "noncallable Lit template handler",
            {SPOOL: edited(SPOOL, spool, "@click=${this.retry}", "@click=${[123, this.retry]}")},
            command=ELEMENT_CHECKS,
            still_passes=TSC,
        ),
        Gate("TypeScript type mismatch", {PROBE: "export const wrongType: string = 42;\n"}, command=ELEMENT_CHECKS),
        Gate(
            "Biome formatting violation",
            {PROBE: "export const badSpacing      = 42;\n"},
            command=("bunx", "biome", "ci", "--error-on-warnings", PROBE),
        ),
    ]


def manifest_gates(manifest: str) -> list[Gate]:
    twice = json.loads(manifest)
    twice["elements"].append({"tag": "filament-spool"})
    bad_route = json.loads(manifest)
    bad_route["routes"][0]["element"] = "filament-unpublished"
    bad_sidebar = json.loads(manifest)
    bad_sidebar["sidebar"][0]["path"] = "/unpublished"
    bad_dependency = json.loads(manifest)
    bad_dependency["uses"] = ["filament"]
    return [
        Gate(
            "tag with the wrong app prefix",
            {MANIFEST: edited(MANIFEST, manifest, '"tag": "filament-spool"', '"tag": "wrong-spool"')},
        ),
        Gate("duplicate published tag", {MANIFEST: json.dumps(twice)}),
        Gate("unpublished route element", {MANIFEST: json.dumps(bad_route)}),
        Gate("undeclared sidebar route", {MANIFEST: json.dumps(bad_sidebar)}),
        Gate("self dependency", {MANIFEST: json.dumps(bad_dependency)}),
    ]


def stylesheet_gates(spool: str) -> list[Gate]:
    return [
        Gate("missing published stylesheet", {SPOOL: edited(SPOOL, spool, 'import "./spool.css";', "")}),
        Gate("unscoped selector list", {STYLE: "filament-spool > p, button { color: red; }\n"}),
        Gate("broad descendant under the element tag", {STYLE: "filament-spool button { color: red; }\n"}),
        Gate("selector escapes to a sibling", {STYLE: "filament-spool + p { color: red; }\n"}),
        Gate(
            "global CSS rule",
            {STYLE: 'filament-spool { color: red; } @font-face {font-family: fixture; src: local("fixture");}\n'},
        ),
        Gate(
            "stylesheet outside the publication",
            {
                SPOOL: edited(
                    SPOOL,
                    spool,
                    "private retry() {",
                    'private retry() {\n    void import("./unpublished.css");',
                ),
                f"{SPOOL_DIR}/unpublished.css": "filament-spool { color: red; }\n",
            },
        ),
    ]


def chunk_gates(spool: str, config: str) -> list[Gate]:
    return [
        Gate(
            "missing published constructor export",
            {SPOOL: edited(SPOOL, spool, "export { FilamentSpool as element };", "export { FilamentSpool };")},
        ),
        # A helper without CSS tests the emitted dependency graph, not the source or stylesheet checks.
        Gate(
            "an emitted chunk eagerly loads another element",
            {
                f"{SOURCE}/elements/catalog/probe.ts": "export function label() { return document.title; }\n",
                SPOOL: 'import { label } from "../catalog/probe";\n'
                + edited(SPOOL, spool, "Looking for its spool…", "${label()}"),
            },
            diagnostic="eagerly loads another element",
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
        ),
        Gate(
            "unsupported Lit subpath",
            {
                SPOOL: 'import { classMap } from "lit/directives/class-map.js";\n'
                + edited(
                    SPOOL,
                    spool,
                    'aria-label="Loading spool"',
                    'class=${classMap({ loading: true })} aria-label="Loading spool"',
                ),
            },
        ),
    ]


def gates(spool: str, manifest: str, config: str) -> list[Gate]:
    return [*source_gates(spool), *manifest_gates(manifest), *stylesheet_gates(spool), *chunk_gates(spool, config)]


def copy_workspace(source: Path, fixture: Path) -> None:
    """Copy the web workspace without installed packages or build output."""
    skipped = shutil.ignore_patterns("node_modules", "dist", "dist-release")
    apps = sorted(path.relative_to(source).as_posix() for path in source.glob("apps/*/web"))
    for name in (*WORKSPACE, *apps):
        target = fixture / name
        target.parent.mkdir(parents=True, exist_ok=True)
        if (source / name).is_dir():
            shutil.copytree(source / name, target, ignore=skipped)
        else:
            shutil.copyfile(source / name, target)
    # A folder named dist inside a help tree is content, not Vite output.
    for pages in source.glob("apps/*/help"):
        shutil.copytree(pages, fixture / pages.relative_to(source), ignore=shutil.ignore_patterns("node_modules"))


def require_rejection(gate: Gate, fixture: Path, env: Mapping[str, str]) -> None:
    if gate.still_passes:
        run(gate.still_passes, cwd=fixture, env=env, capture=True)
    result = run(gate.command, cwd=fixture, env=env, capture=True, check=False)
    if result.returncode == 0:
        raise ToolError(f"Unexpected pass: {gate.label}")
    if gate.diagnostic and gate.diagnostic not in f"{result.stdout}\n{result.stderr}":
        raise ToolError(f"Wrong rejection for {gate.label}: {result.stdout}\n{result.stderr}")


def check_gate(gate: Gate, fixture: Path, env: Mapping[str, str]) -> None:
    """Break the workspace, require the gate's command to fail, and put the workspace back."""
    before = {name: (fixture / name).read_text() if (fixture / name).exists() else None for name in gate.files}
    try:
        for name, text in gate.files.items():
            (fixture / name).parent.mkdir(parents=True, exist_ok=True)
            (fixture / name).write_text(text)
        require_rejection(gate, fixture, env)
    finally:
        for name, original in before.items():
            if original is None:
                (fixture / name).unlink()
            else:
                (fixture / name).write_text(original)
    print(f"Rejected: {gate.label}")


def check(source: Path = ROOT) -> None:
    """Build the copied workspace, reject each broken one, then build it again unbroken."""
    env = {**os.environ, "CI": "1", "NO_COLOR": "1", "PRISM3D_BARE_APP": "filament"}
    broken = gates(*((source / name).read_text() for name in (SPOOL, MANIFEST, CONFIG)))
    with tempfile.TemporaryDirectory() as directory:
        fixture = Path(directory)
        copy_workspace(source, fixture)
        # Biome reads .gitignore only inside a repository.
        run(["git", "init", "-q"], cwd=fixture)
        run(["bun", "install", "--frozen-lockfile"], cwd=fixture, env=env)
        run(["bun", "run", "build:bare"], cwd=fixture, env=env)
        run(["bunx", "biome", "ci", "--error-on-warnings", "apps", "host", "shared"], cwd=fixture, env=env)
        for gate in broken:
            check_gate(gate, fixture, env)
        run(APP_BUILD, cwd=fixture, env=env)
        run(HOST, cwd=fixture, env=env)
        check_publications(fixture, env)


def main(argv: Sequence[str]) -> int:
    """Return the exit status for the command line."""
    if argv:
        print("Usage: python3 -m tools.ci.lit_build", file=sys.stderr)
        return 2
    return exit_status(check)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
