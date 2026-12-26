"""Map a changed repository path to the release units that ship it (ADR 0032)."""

from collections.abc import Mapping

from tools.ci import browser_apps
from tools.ci.web_owners import TEST_NAME
from tools.release.package_alpha import BUNDLES

WORKSHOP = frozenset({"workshop"})
FILAMENT = frozenset({"filament"})
BOTH = WORKSHOP | FILAMENT
PACKAGE_UNITS = {"prism3d": WORKSHOP, "filament": FILAMENT, "postgres": BOTH | {"postgres"}}

# host/web/releases.ts: Workshop with optional Production, and standalone Filament.
# Storage is also a reader in the service contract map, not a separate product.
COMMON = {"filament", "settings", "help", "storage"}
INSTALLED = COMMON | {"printers", "projects", "production"}

SHARED_INPUTS = {
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "package.json",
    "bun.lock",
    "Dockerfile",
    ".dockerignore",
    "docker/fetch-catalog.sh",
    "docker/filament-catalog.Dockerfile",
    "tools/release/ghcr.py",
    "tools/release/package_alpha.py",
    "tools/release/products.py",
    "crates/contracts/Cargo.toml",
    "shared/contracts/Cargo.toml",
    "observations/service/Cargo.toml",  # Only the manifest enters the Docker build until a product links it.
}
SHARED_TREES = (
    "host/service/",
    "host/web/",
    "storage/service/",
    "crates/host-db/",
    "crates/identity/",
    "crates/ai/",
    "crates/home-assistant/",
    "shared/http/",
    "shared/snapshots/",
    "shared/home-assistant/",
    "shared/web/",
)
WORKSHOP_INPUTS = {
    "apps/filament/service/src/bundled.rs",
    "deploy/container/entrypoint.sh",
    "scripts/filaments.ts",  # Printer details, not the shared Filament catalog.
    "host/service/src/release.rs",
    "host/service/src/identity/production.rs",
    "host/web/src/workshop-release.ts",
    "host/web/src/workshop-route.ts",
}
WORKSHOP_TREES = (
    "crates/prism3d/",
    "host/service/src/release/",
    "host/web/workshop/",
    "host/web/projects/",
    "host/web/src/release/",
)
FILAMENT_INPUTS = {
    "deploy/compose/filament.settings.yaml",  # Downloaded separately from the Compose archive.
    "apps/filament/service/src/main.rs",
    "apps/filament/service/src/standalone.rs",
}
NON_INPUTS = {
    "LICENSE",
    ".coderabbit.yaml",
    ".editorconfig",
    ".gitattributes",
    ".gitignore",
    "biome.json",
    "clippy.toml",
    "codecov.yml",
    "justfile",
    "mise.toml",
    "pyproject.toml",
    "rustfmt.toml",
    "host/web/check-no-react.ts",
    "host/web/index.html",
    "host/web/src/main.ts",
    "host/web/src/bare.css",
    "host/web/vite.config.ts",
    "shared/web/check-help.ts",
    "shared/web/dependency-cruiser.mjs",
    "shared/web/figma-components.json",
    "shared/web/figma-tokens.json",
}
NON_PRODUCT_TREES = (
    ".agents/",
    ".github/",
    ".rwx/",
    ".semgrep/",
    "docs/",
    "e2e/",
    "site/",
    "tools/",
    "apps/filament/service/api/",
    "crates/observations-bench/",
    "crates/test-support/",
    "host/service/examples/",
    "observations/service/",
)


def _installed_in(owners: set[str]) -> frozenset[str] | None:
    if not owners or not owners <= INSTALLED:
        return None
    return BOTH if owners & COMMON else WORKSHOP


def _contract(path: str, owners: set[str]) -> frozenset[str] | None:
    if owners:
        return _installed_in(owners)
    # CI's empty set means "all checks", not "no readers". Only known common
    # types and Host ports outside the owner map have a release decision.
    module = path.split("/src/", 1)[1]
    if module == "host/production_access_v1.rs":
        return WORKSHOP
    if module.startswith("snapshots_v1/") or module in {
        "host/ai_v1.rs",
        "host/configuration_v1.rs",
        "host/filament_access_v1.rs",
        "host/identity_v1.rs",
        "host/source_bindings_v1.rs",
        "lib.rs",
        "ids.rs",
        "machines.rs",
        "recovery_v1.rs",
        "snapshots_v1.rs",
    }:
        return BOTH
    return None


def _non_product(path: str) -> bool:
    *directories, name = path.split("/")
    return (
        path in NON_INPUTS
        or path.startswith(NON_PRODUCT_TREES)
        or any(part in {"tests", "__tests__"} or part.endswith("_tests") for part in directories)
        or name in {"tests.rs", "test_database.rs", "testing.rs", "fixtures.rs"}
        or name.endswith(("_tests.rs", ".d.ts", ".md"))
        or TEST_NAME.search(name) is not None
    )


def _payload(path: str, owner: str | None, consumers: Mapping[str, set[str]]) -> frozenset[str] | None:
    if path in WORKSHOP_INPUTS or path.startswith(WORKSHOP_TREES):
        return WORKSHOP
    if path.startswith(SHARED_TREES):
        return BOTH
    if (owners := browser_apps.module_owners(path)) is not None:
        return _contract(path, owners)
    if owner and path.startswith((f"apps/{owner}/service/", f"apps/{owner}/web/", "crates/filament/")):
        return _installed_in(browser_apps.publication_owners(path, consumers) or {owner})
    return None


def _package(path: str) -> frozenset[str] | None:
    if path.startswith("deploy/charts/"):
        return PACKAGE_UNITS.get(path.split("/", 3)[2])
    for bundle in BUNDLES:
        if path in bundle.files:
            return PACKAGE_UNITS.get(bundle.product)
    if path in FILAMENT_INPUTS:
        return FILAMENT
    if path in SHARED_INPUTS:
        return BOTH
    return None


def classify(path: str, consumers: Mapping[str, set[str]]) -> frozenset[str] | None:
    """Return affected units, an empty set for a known non-input, or None for owner review."""
    if package := _package(path):
        return package
    owner = browser_apps.app_owner(path)
    if path.startswith("apps/") and owner is None:
        return None
    # Help is packaged content, even when written in Markdown.
    if owner and path.startswith(f"apps/{owner}/help/"):
        return _installed_in({owner})
    if _non_product(path):
        return frozenset()
    return _payload(path, owner, consumers)
