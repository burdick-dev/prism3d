"""Select the isolated browser suites; not the Rust, coverage or release jobs."""

import json
from collections.abc import Iterable, Mapping
from pathlib import Path

APP_PATHS = {
    "filament": (
        "apps/filament/",
        "crates/filament-service/",
        "crates/filament/",
        "web/filament/",
        "web/src/filament/",
        "e2e/bare-host.filament.",
    ),
    "printers": ("apps/printers/",),
    "production": ("apps/production/web/", "e2e/bare-host.production."),
    "projects": ("apps/projects/", "web/projects/"),
    "settings": ("apps/settings/",),
}

# In-process ports have no web manifest. These are the app lanes affected by the
# owner/reader pairs in docs/development/module-contracts.md, not a replacement
# for the service integration tests or a claim that every adapter is wired.
MODULE_CONSUMERS = {
    "machines/materials_v1": ("filament", "printers"),
    "machines/units_v1": ("filament", "printers"),
    "machines/usage_v1": ("filament", "printers"),
    "machines/print_records_v1": ("printers", "projects"),
    "observations/": ("filament", "printers"),
    "storage/": ("filament", "projects"),
    "filament/": ("filament", "printers"),
}
CONTRACT_ROOTS = ("crates/contracts/src/", "shared/contracts/src/")
SHARED_INPUTS = (
    "host/",
    "shared/",
    "web/",
    "crates/prism3d/",
    "crates/ai/",
    "crates/home-assistant/",
    "crates/identity/",
    "e2e/apps/",
    "e2e/contracts/",
    ".github/workflows/",
)
SHARED_FILES = frozenset(
    {
        "bun.lock",
        "package.json",
        "e2e/bun.lock",
        "e2e/package.json",
        "e2e/apps.config.ts",
        "e2e/browser-scratch.ts",
        "e2e/contracts.config.ts",
        "e2e/owner.config.ts",
        "e2e/owner-session.config.ts",
        "e2e/owner-session.ts",
        "e2e/release-document.ts",
        "e2e/spool-reading.ts",
        "e2e/printer-fixture.ts",
        "e2e/required.ts",
        "e2e/tsconfig.json",
        "tools/ci/browser_apps.py",
        "tools/ci/changes.py",
    }
)


def published_uses(root: Path) -> dict[str, set[str]]:
    """Read actual browser publication dependencies from the app manifests."""
    consumers: dict[str, set[str]] = {}
    for app in APP_PATHS:
        path = root / "apps" / app / "web" / "manifest.json"
        if path.is_file():
            for owner in json.loads(path.read_text())["uses"]:
                consumers.setdefault(owner, set()).add(app)
    return consumers


def _app_path(path: str, consumers: Mapping[str, set[str]]) -> set[str] | None:
    for app, prefixes in APP_PATHS.items():
        if path in (
            f"apps/{app}/web/manifest.json",
            f"e2e/contracts/{app}.browser.ts",
            f"e2e/contracts/{app}-settings.browser.ts",
        ) or path.startswith(f"e2e/contracts/stand-ins/{app}/"):
            return {app, *consumers.get(app, set())}
        if path.startswith((*prefixes, f"e2e/apps/{app}/")) or (
            path.startswith(f"e2e/{app}-") and path.endswith("owner.browser.ts")
        ):
            return {app}
    return None


def _contract_path(path: str) -> set[str] | None:
    root = next((prefix for prefix in CONTRACT_ROOTS if path.startswith(prefix)), None)
    if root is None:
        return None
    module = path.removeprefix(root)
    for port, apps in MODULE_CONSUMERS.items():
        if module == f"{port}.rs" or module.startswith(port.rstrip("/") + "/"):
            return set(apps)
    # An unclassified or shared types change must not lose a consumer.
    return set(APP_PATHS)


def browser_apps(paths: Iterable[str], consumers: Mapping[str, set[str]]) -> list[str]:
    """Select owners for implementation changes and also readers for contract changes."""
    changed = list(filter(None, paths))
    if not changed:
        return sorted(APP_PATHS)
    selected: set[str] = set()
    for path in changed:
        apps = _app_path(path, consumers)
        if apps is None:
            apps = _contract_path(path)
        if apps is not None:
            selected.update(apps)
        elif path in SHARED_FILES or path.startswith(SHARED_INPUTS):
            return sorted(APP_PATHS)
    return sorted(selected)
