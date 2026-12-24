"""Decide which suites a pull request needs from the files it changed."""

import fnmatch
import json
import os
import sys
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass, replace
from pathlib import Path

from tools.ci.browser_apps import APP_PATHS, app_owner, module_owners, publication_owners, published_uses
from tools.ci.coverage.codecov import base_has_owner_coverage
from tools.ci.pr_merge import tested_merge
from tools.process import exit_status, output

# Shell `case` patterns, where `*` also matches `/`.
DOCUMENTATION = (
    "README.md",
    "LICENSE",
    "AGENTS.md",
    "CONTRIBUTING.md",
    "SECURITY.md",
    "docs/*",
    ".github/ISSUE_TEMPLATE/*",
    ".github/PULL_REQUEST_TEMPLATE.md",
    ".github/CODEOWNERS",
    "*.md",
)
APPS = frozenset(APP_PATHS)
SERVICES = APPS - {"settings"} | {"host", "shared", "storage"}
WEB = APPS | {"host", "shared"}
COMPOSED_BACKENDS = ("postgres",)

SHARED_INPUTS = (
    "host/",
    "shared/",
    "crates/prism3d/",
    "crates/ai/",
    "crates/home-assistant/",
    "crates/host-db/",
    "crates/identity/",
    "crates/contracts/",
    "crates/test-support/",
    ".github/workflows/",
    ".github/actions/",
    "deploy/",
    "docker/",
    "tools/ci/",
)
SHARED_FILES = {"Dockerfile", ".dockerignore", "codecov.yml"}

# Temporary in-tree Rust dependencies that do not yet go through a versioned
# port. Only provider inputs, not changes confined to a provider's tests,
# need these integration consumers. The prism3d bundle harness runs in Printers.
LEGACY_SERVICE_READERS = {
    "filament": frozenset({"printers"}),
    "printers": frozenset({"filament"}),
    "production": frozenset({"printers", "projects"}),
    "projects": frozenset({"printers"}),
    "storage": frozenset({"filament", "projects", "printers"}),
}


@dataclass(frozen=True)
class Selection:
    """Owners checked in each layer and the real composed workshop backends."""

    service: frozenset[str] = frozenset()
    web: frozenset[str] = frozenset()
    browser: frozenset[str] = frozenset()
    composed: tuple[str, ...] = ()

    @property
    def coverage(self) -> list[str]:
        return sorted([*(f"{owner}-service" for owner in self.service), *(f"{owner}-web" for owner in self.web)])

    def outputs(self) -> dict[str, str]:
        values = {
            "service-owners": sorted(self.service),
            "web-owners": sorted(self.web),
            "browser-apps": sorted(self.browser),
            "composed-backends": list(self.composed),
            "coverage-owners": self.coverage,
        }
        return {key: json.dumps(value, separators=(",", ":")) for key, value in values.items()}


FULL = Selection(SERVICES, WEB, APPS, COMPOSED_BACKENDS)


def matches(path: str, patterns: Iterable[str]) -> bool:
    """Say whether a path matches any pattern."""
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns)


def service_owners(path: str, owner: str) -> frozenset[str]:
    """Keep direct provider/consumer integration coverage while crates are still linked."""
    if "/tests/" in path:
        return frozenset({owner})
    consumers = LEGACY_SERVICE_READERS.get(owner, frozenset())
    if path.startswith("crates/filament/"):
        # Host AI links the Filament import library, not the Filament service.
        consumers |= {"host"}
    return consumers | {owner}


def app_change(path: str, owner: str) -> Selection:
    """Check the implementation layer and its browser, not unrelated builds."""
    app = frozenset({owner})
    if path.startswith("e2e/"):
        return Selection(browser=app)
    if path.startswith(f"apps/{owner}/web/") or owner == "settings":
        return Selection(web=app, browser=app)
    if path.startswith((f"apps/{owner}/service/", "crates/")):
        return Selection(service=service_owners(path, owner), browser=app)
    return Selection(service=app, web=app, browser=app)


def affected(path: str, consumers: Mapping[str, set[str]]) -> Selection:
    """Select the narrowest checks that can verify a changed boundary."""
    published = frozenset(publication_owners(path, consumers))
    if published:
        return Selection(web=published, browser=published, composed=COMPOSED_BACKENDS)
    modules = module_owners(path)
    if modules is not None:
        if not modules:
            return FULL
        apps = APPS & modules
        return Selection((SERVICES & modules) | {"shared"}, apps, apps, COMPOSED_BACKENDS)
    owner = app_owner(path)
    if owner is not None:
        return app_change(path, owner)
    if path.startswith("storage/service/"):
        return Selection(service=service_owners(path, "storage"))
    if path in SHARED_FILES or path.startswith(SHARED_INPUTS) or path.startswith("compose"):
        return FULL
    if path in {"Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "clippy.toml"}:
        return Selection(service=SERVICES, composed=COMPOSED_BACKENDS)
    if path in {"bun.lock", "package.json", "biome.json"}:
        return Selection(web=WEB, browser=APPS, composed=COMPOSED_BACKENDS)
    if path.startswith(("e2e/", "tools/e2e/")):
        return Selection(browser=APPS, composed=COMPOSED_BACKENDS)
    # A new workspace input or owner is not a reason to run less than before.
    return FULL


def select(changed: Sequence[str], consumers: Mapping[str, set[str]]) -> Selection:
    """Select from the tested tree delta; docs skip app jobs and an empty diff runs all."""
    paths = list(filter(None, changed))
    if not paths:
        return FULL
    selected = [affected(path, consumers) for path in paths if not matches(path, DOCUMENTATION)]
    service = frozenset().union(*(plan.service for plan in selected))
    web = frozenset().union(*(plan.web for plan in selected))
    browser = frozenset().union(*(plan.browser for plan in selected))
    composed = COMPOSED_BACKENDS if len(browser) > 1 or any(plan.composed for plan in selected) else ()
    return Selection(service, web, browser, composed)


def write_selection(env: Mapping[str, str]) -> None:
    """Compare the tested merge with its base parent and write the selected suites."""
    merge = tested_merge(env)
    command = ["git", "diff", "--no-renames", "--name-only", "-z", merge.base_sha, merge.merge_sha, "--"]
    changed = list(filter(None, output(command).split("\0")))
    selection = select(changed, published_uses(Path.cwd()))
    flags = selection.coverage
    if flags and flags != FULL.coverage and not base_has_owner_coverage(env["GITHUB_REPOSITORY"], merge.base_sha):
        print(f"No complete owner coverage on tested base {merge.base_sha}; collecting all owner reports")
        selection = replace(selection, service=SERVICES, web=WEB)
    with Path(env["GITHUB_OUTPUT"]).open("a") as outputs:
        for key, value in selection.outputs().items():
            outputs.write(f"{key}={value}\n")
            print(f"{key}: {value}")


def main(argv: Sequence[str]) -> int:
    """Return the exit status for the change filter."""
    del argv
    return exit_status(lambda: write_selection(os.environ))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
