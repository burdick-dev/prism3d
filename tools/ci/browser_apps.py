"""Current app paths and owner/consumer relationships used by affected CI."""

import json
from collections.abc import Mapping
from pathlib import Path

APP_PATHS = {
    "filament": (
        "apps/filament/",
        # Tested-merge selection also classifies deletions from the old root.
        "crates/filament-service/",
        "crates/filament/",
    ),
    "help": ("apps/help/",),
    "printers": ("apps/printers/",),
    "production": ("apps/production/",),
    "projects": ("apps/projects/",),
    "settings": ("apps/settings/",),
}

# The owner/reader pairs in docs/development/module-contracts.md. Selection
# includes contract clients even when a particular release has not wired the port.
MODULE_CONSUMERS = {
    "machines/materials_v1": ("filament", "printers"),
    "machines/units_v1": ("filament", "printers"),
    "machines/usage_v1": ("filament", "printers"),
    "machines/replay_v1": ("filament", "printers"),
    "machines/print_records_v1": ("printers", "projects"),
    "machines/readiness_v1": ("filament", "printers", "production"),
    "machines/dispatch_v1": ("printers", "production"),
    "machines/protected_dispatch_v1": ("printers", "production", "projects"),
    "production/": ("printers", "production", "projects"),
    "projects/": ("production", "projects"),
    "observations/": ("filament", "printers"),
    "storage/": ("filament", "projects", "storage"),
    "filament/": ("filament", "printers", "production"),
}
CONTRACT_ROOTS = ("crates/contracts/src/", "shared/contracts/src/")


def published_uses(root: Path) -> dict[str, set[str]]:
    """Read actual browser publication dependencies from the app manifests."""
    consumers: dict[str, set[str]] = {}
    for app in APP_PATHS:
        path = root / "apps" / app / "web" / "manifest.json"
        if path.is_file():
            for owner in json.loads(path.read_text())["uses"]:
                consumers.setdefault(owner, set()).add(app)
    return consumers


def publication_owners(path: str, consumers: Mapping[str, set[str]]) -> set[str]:
    """Return the app and its direct browser consumers for public surfaces."""
    for app in APP_PATHS:
        if path in (
            f"apps/{app}/web/manifest.json",
            f"e2e/contracts/{app}.browser.ts",
            f"e2e/contracts/{app}-settings.browser.ts",
        ) or path.startswith(f"e2e/contracts/stand-ins/{app}/"):
            return {app, *consumers.get(app, set())}
    return set()


def app_owner(path: str) -> str | None:
    """Find the app that owns an implementation, including its existing tests."""
    for app, prefixes in APP_PATHS.items():
        if path.startswith((*prefixes, f"e2e/apps/{app}/", f"e2e/bare-host.{app}.")) or (
            path.startswith(f"e2e/{app}-") and path.endswith("owner.browser.ts")
        ):
            return app
    return None


def module_owners(path: str) -> set[str] | None:
    """Return owners and readers of a versioned port, or all on unknown changes."""
    root = next((prefix for prefix in CONTRACT_ROOTS if path.startswith(prefix)), None)
    if root is None:
        return None
    module = path.removeprefix(root)
    for port, apps in MODULE_CONSUMERS.items():
        if module == f"{port}.rs" or module.startswith(port.rstrip("/") + "/"):
            return set(apps)
    # An unclassified or shared types change must not lose a consumer.
    return set()
