"""Non-matrix checks and the inputs they read."""

import fnmatch

from tools.ci.browser_apps import APP_PATHS
from tools.e2e.screenshots import CAPTURES

# Named per app: a `*` there would also match a `help` folder deeper in an app's source.
HELP_PAGES = tuple(f"apps/{app}/help/*" for app in APP_PATHS)
CAPTURE_ONLY = (
    "e2e/site.capture*.ts",
    "e2e/screenshots.yaml",
    "e2e/run-screenshots.sh",
    "e2e/fixtures/library-label.png",
)

INPUTS: dict[str, tuple[str, ...]] = {
    "workflows": (".github/workflows/*", ".github/actions/*", ".github/dependabot.yml"),
    "shell": (".agents/prepare", ".agents/setup", "*.sh"),
    "python": (
        ".agents/setup",
        "tools/*",
        "justfile",
        "pyproject.toml",
        "codecov.yml",
        ".github/workflows/*",
        ".github/actions/*",
        "*.sh",
    ),
    "docs": ("*.md", "justfile", "package.json", "*/package.json", "tools/ci/docs.py"),
    "source": ("*.rs", "*.ts", "*.tsx", "*.css", "tools/ci/ratchet*", "tools/ci/budget.py"),
    "migrations": ("*/migrations/*", "tools/ci/migration_numbers.py"),
    "screenshots": (
        *(path.as_posix() for path in CAPTURES),
        *CAPTURE_ONLY,
        "e2e/filament-inventory.ts",
        "e2e/label-files.ts",
        "e2e/projects-owner-files.ts",
    ),
    "tokens": (
        "shared/web/figma-tokens.json",
        "shared/web/foundation-tokens.css",
        "shared/web/appearance-canvas.css",
        "docs/design/tokens.md",
        "tools/design/*",
    ),
    "queries": ("*/src/*.rs", "tools/ci/ast-grep/owner-queries/*", "bun.lock", "package.json"),
    "timeouts": (
        "apps/projects/service/src/discover/*",
        "tools/ci/ast-grep/sgconfig.yml",
        "tools/ci/ast-grep/rules/*",
        "tools/ci/ast-grep/tests/*",
        "bun.lock",
        "package.json",
    ),
    "help": (
        *HELP_PAGES,
        "apps/*/web/manifest.json",
        "shared/web/check-help.ts",
        "shared/web/src/help/*",
        "shared/web/src/manifest.ts",
        "bun.lock",
        "package.json",
    ),
    "site": (
        "site/*",
        "e2e/site.*.ts",
        "apps/filament/service/api/v1.yaml",
        "apps/filament/service/api/spoolman/spoolman.yaml",
        *HELP_PAGES,
        "apps/*/web/manifest.json",
        "host/web/releases.ts",
        "host/web/app-build.ts",
        "shared/web/*.css",
        "shared/web/favicon.svg",
        "shared/web/src/brand-mark.ts",
        "shared/web/src/appearance.ts",
        "shared/web/__tests__/help/fixtures.ts",
        "shared/web/__tests__/setup.ts",
        "shared/web/src/help/*",
        "shared/web/src/manifest.ts",
        "shared/web/tsconfig.json",
        "shared/web/package.json",
        "bun.lock",
        "package.json",
    ),
    "api": (
        "apps/filament/service/api/*",
        "apps/filament/service/src/public_api*",
        "apps/filament/service/src/spoolman*",
        "tools/ci/openapi_compatibility*",
        "bun.lock",
        "package.json",
    ),
    "biome-config": (
        "biome.json",
        "package.json",
        "bun.lock",
        "tools/ci/biome/*",
        "tools/ci/tests/biome_plugins_test.py",
        "tools/ci/web_lint.py",
    ),
    "browser-tooling": ("e2e/*.ts", "e2e/*.json", "e2e/*.lock", "package.json", "bun.lock"),
    "catalog-script": ("scripts/*", "package.json", "bun.lock", "Dockerfile"),
    "catalog": (
        "Dockerfile",
        ".dockerignore",
        "docker/fetch-catalog.sh",
        "docker/filament-catalog.Dockerfile",
        "tools/packaging/catalog_override.py",
        "tools/process.py",
    ),
    "workshop-package": (
        "compose.yaml",
        "deploy/compose/external-db.yaml",
        "deploy/compose/no-*.yaml",
        "deploy/compose/postgres.yaml",
        "deploy/compose/tailscale.yaml",
        "deploy/compose/telemetry.yaml",
        "deploy/charts/prism3d/*",
        "deploy/charts/postgres/*",
        "e2e/mixed-postgres.yaml",
        "tools/packaging/workshop.py",
        "tools/packaging/checks.py",
        "tools/packaging/sqlite_claim.py",
        "tools/process.py",
    ),
    "filament-package": (
        "compose.filament.yaml",
        "deploy/compose/filament.*.yaml",
        "deploy/charts/filament/*",
        "tools/packaging/filament.py",
        "tools/packaging/checks.py",
        "tools/packaging/sqlite_claim.py",
        "tools/process.py",
    ),
    "tailscale-package": ("compose.yaml", "deploy/compose/tailscale.yaml"),
    "project-storage": (
        "compose.yaml",
        "deploy/compose/project-s3.yaml",
        "deploy/charts/prism3d/*",
        "e2e/projects-standalone.yaml",
        "tools/packaging/project_storage.py",
        "tools/packaging/checks.py",
        "tools/process.py",
    ),
    "project-search": (
        "compose.yaml",
        "deploy/container/searxng.template.yml",
        "tools/packaging/project_search.py",
        "tools/packaging/checks.py",
        "tools/process.py",
    ),
}
SCRIPT_CHECKS = frozenset({"python", "shell", "source", "tokens"})
LINT_CHECKS = frozenset(
    {"workflows", "queries", "timeouts", "api", "help", "site", "biome-config", "browser-tooling", "catalog-script"}
)
PACKAGE_CHECKS = frozenset(
    {"catalog", "workshop-package", "filament-package", "tailscale-package", "project-storage", "project-search"}
)
# These run beside the selection or as their own sandbox, not in a tool job.
CHECKS = SCRIPT_CHECKS | LINT_CHECKS | PACKAGE_CHECKS | {"migrations", "docs", "screenshots"}


def checks_for(path: str) -> frozenset[str]:
    """Select the validators of this input, independently of application suites."""
    return frozenset(
        check for check, patterns in INPUTS.items() if any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns)
    )
