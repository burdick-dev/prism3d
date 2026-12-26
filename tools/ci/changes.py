"""Decide which suites a pull request needs from the files it changed."""

import fnmatch
import json
import os
import sys
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass, replace
from pathlib import Path

from tools.ci.browser_apps import APP_PATHS, app_owner, module_owners, publication_owners, published_uses
from tools.ci.check_inputs import (
    CAPTURE_ONLY,
    CHECKS,
    COMPONENT_SPEC,
    HELP_PAGES,
    VISUAL_INPUTS,
    WEB_TESTS,
    checks_for,
)
from tools.ci.check_steps import JOBS, PACKAGE
from tools.ci.pr_merge import tested_merge
from tools.ci.rust_owners import COMPOSITION, OWNER_PACKAGES, PEER_TESTS
from tools.e2e.hosted import COMPOSED_BACKENDS, OWNER_ENGINES, STANDALONE
from tools.process import exit_status, output

# Shell `case` patterns, where `*` also matches `/`.
DOCUMENTATION = (
    "README.md",
    "LICENSE",
    "AGENTS.md",
    "CONTRIBUTING.md",
    "SECURITY.md",
    "docs/*",
    ".coderabbit.yaml",
    ".github/ISSUE_TEMPLATE/*",
    ".github/PULL_REQUEST_TEMPLATE.md",
    ".github/CODEOWNERS",
    "*.md",
)
# A generated document is checked against its source, so a change to it is not skipped as prose.
GENERATED_DOCUMENTS = ("docs/design/tokens.md",)
APPS = frozenset(APP_PATHS)
SERVICES = frozenset(OWNER_PACKAGES)
WEB = APPS | {"host", "shared"}
INTEGRATIONS = frozenset({COMPOSITION, *PEER_TESTS})

# Exercise all checks when the selector or the commands it dispatches change.
WORKFLOW_CANARY = (
    "tools/ci/changes.py",
    "tools/ci/check_inputs.py",
    "tools/ci/check_steps.py",
    "tools/ci/rwx.py",
    "tools/ci/pr_merge.py",
    "tools/ci/browser_apps.py",
)
SHARED_COVERAGE = (
    ".github/workflows/main-coverage.yml",
    ".github/actions/publish-coverage/*",
    "codecov.yml",
    "tools/ci/coverage/*",
)


@dataclass(frozen=True)
class Selection:
    """Independent owners, their integration evidence, and input-specific checks."""

    service: frozenset[str] = frozenset()
    web: frozenset[str] = frozenset()
    browser: frozenset[str] = frozenset()
    composed: tuple[str, ...] = ()
    integration: frozenset[str] = frozenset()
    checks: frozenset[str] = frozenset()
    standalone: frozenset[str] = frozenset()
    visual: bool = False

    @property
    def sandboxes(self) -> list[str]:
        """Each real owner must finish the same suite on both engines, independently of the bundle."""
        return [
            *(f"composed-{backend}" for backend in self.composed),
            # The workshop and capture suites share image builds, never their seeded state.
            *(["screenshots"] if self.composed or "screenshots" in self.checks else []),
            *(f"{owner}-{engine}" for owner in sorted(self.standalone) for engine in OWNER_ENGINES),
        ]

    @property
    def rust_lint(self) -> frozenset[str]:
        # Host owns the bundle sources in Codecov; never replace its flag
        # without the bundle's test maps.
        return self.service | ({COMPOSITION} if "host" in self.service else self.integration & {COMPOSITION})

    @property
    def rust_lanes(self) -> frozenset[str]:
        # The independent lane already runs the peer target if both were selected.
        peers = {lane for lane in self.integration & PEER_TESTS.keys() if PEER_TESTS[lane][0] not in self.service}
        return self.rust_lint | peers

    @property
    def tool_jobs(self) -> frozenset[str]:
        return frozenset(
            job for job, steps in JOBS.items() if not self.checks.isdisjoint(steps) or (job == "lint" and self.web)
        )

    @property
    def coverage(self) -> list[str]:
        return sorted([*(f"{owner}-service" for owner in self.service), *(f"{owner}-web" for owner in self.web)])

    def outputs(self) -> dict[str, str]:
        values = {
            "service-owners": sorted(self.service),
            "web-owners": sorted(self.web),
            "browser-apps": sorted(self.browser),
            "composed-backends": list(self.composed),
            "standalone-owners": sorted(self.standalone),
            "e2e-suites": self.sandboxes,
            "coverage-owners": self.coverage,
            "rust-integration": sorted(self.integration),
            "rust-lanes": sorted(self.rust_lanes),
            "rust-lint": sorted(self.rust_lint),
            "checks": sorted(self.checks),
            "tool-jobs": sorted(self.tool_jobs),
            "visual": self.visual,
        }
        return {key: json.dumps(value, separators=(",", ":")) for key, value in values.items()}


FULL = Selection(SERVICES, WEB, APPS, COMPOSED_BACKENDS, INTEGRATIONS, CHECKS, STANDALONE)


def matches(path: str, patterns: Iterable[str]) -> bool:
    """Say whether a path matches any pattern."""
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns)


def tests_only(path: str) -> bool:
    return matches(path, ("*/tests/*", "*/tests.rs", "*_tests.rs"))


def service_change(path: str, owner: str) -> Selection:
    owners = frozenset({owner})
    if tests_only(path):
        return Selection(service=owners)
    integrations = frozenset({COMPOSITION})
    if owner == "printers":
        integrations |= {"filament-machines"}
    elif owner == "production":
        integrations |= {"projects-production"}
    elif owner == "storage":
        # Both services link and use the Storage implementation at runtime.
        owners |= {"filament", "projects"}
    elif path.startswith("crates/filament/"):
        owners |= {"host"}  # Host AI links the import library, not the service.
    return Selection(owners, browser=frozenset({owner}) & APPS, composed=COMPOSED_BACKENDS, integration=integrations)


def app_change(path: str, owner: str) -> Selection | None:
    """Check the implementation layer and its browser, not unrelated builds."""
    app = frozenset({owner})
    # Vite publishes the owner's help. Content alone needs no browser or service suite.
    if matches(path, HELP_PAGES):
        return Selection(web=app)
    if path.startswith("crates/filament/tests/fixtures/invoices/"):
        return Selection(service=app, browser=app, standalone=app)
    if path.startswith("e2e/"):
        if owner in STANDALONE and path.endswith("owner.browser.ts"):
            return Selection(standalone=app)
        return Selection(browser=app)
    if path.startswith(f"apps/{owner}/web/"):
        return Selection(web=app, browser=app, composed=COMPOSED_BACKENDS)
    if path.startswith("apps/filament/service/api/"):
        # The versioned docs and client fixtures are not build inputs to Rust.
        return Selection()
    if path.startswith((f"apps/{owner}/service/", "crates/")):
        return service_change(path, owner)
    return None


def affected(path: str, consumers: Mapping[str, set[str]]) -> Selection | None:
    """Select the narrowest checks that can verify a changed boundary."""
    published = frozenset(publication_owners(path, consumers))
    if published:
        inventory = {"printers"} if path == "apps/production/web/manifest.json" else set()
        return Selection(web=published, browser=published | inventory, composed=COMPOSED_BACKENDS)
    modules = module_owners(path)
    if modules is not None:
        if not modules:
            return None
        apps = APPS & modules
        return Selection((SERVICES & modules) | {"shared"}, apps, apps, COMPOSED_BACKENDS, frozenset({COMPOSITION}))
    owner = app_owner(path)
    if owner is not None:
        return app_change(path, owner)
    return workspace_change(path)


def workspace_change(path: str) -> Selection | None:
    """Check non-app inputs; None requests the visible full-plan fallback."""
    if matches(path, (COMPONENT_SPEC, "e2e/apps/figma/*", "e2e/run-components.sh", "tools/e2e/components.py")):
        return Selection(browser=APPS - {"production"})
    if path.startswith("storage/service/"):
        return service_change(path, "storage")
    if path == ".rwx/benchmark.yml":
        return Selection(checks=frozenset({"python"}))
    if matches(path, WORKFLOW_CANARY):
        return FULL
    if path.startswith(("tools/ci/coverage/tests/", "tools/e2e/tests/")):
        return Selection()
    if path in {"tools/ci/rust_owners.py", "tools/ci/rust_postgres.py", "tools/ci/rust_fixtures.py"}:
        return Selection(service=SERVICES)
    if matches(path, ("tools/ci/web_owners.py", "tools/ci/coverage/web_lcov.py", "tools/ci/lit_*")):
        return Selection(web=WEB)
    if matches(path, SHARED_COVERAGE):
        return Selection(service=SERVICES, web=WEB)
    if path.startswith("tools/e2e/"):
        return Selection(composed=COMPOSED_BACKENDS, standalone=STANDALONE)
    if path == "host/service/examples/projects_host.rs":
        return Selection(service=frozenset({"host"}), standalone=frozenset({"projects"}))
    if path.startswith("crates/prism3d/"):
        return service_change(path, "host")
    if path.startswith(("host/service/", "crates/ai/", "crates/home-assistant/", "crates/identity/")):
        plan = service_change(path, "host")
        return plan if tests_only(path) else replace(plan, service=plan.service | {"filament"})
    if path.startswith(("shared/http/", "shared/home-assistant/")):
        # printer-service and Host (identity or Home Assistant) link these;
        # Filament calls those Host libraries and its real Machines test ports.
        owners = frozenset({"shared", "host", "printers", "filament"})
        return Selection(service=owners, composed=COMPOSED_BACKENDS)
    if tests_only(path) and path.startswith("crates/contracts/"):
        return Selection(service=frozenset({"shared"}))
    if matches(
        path,
        (
            "Cargo.toml",
            "Cargo.lock",
            "rust-toolchain.toml",
            "clippy.toml",
            "rustfmt.toml",
            "crates/test-support/*",
            "crates/host-db/*",
            "shared/snapshots/*",
            "crates/contracts/Cargo.toml",
        ),
    ):
        return Selection(service=SERVICES, composed=COMPOSED_BACKENDS)
    if path.startswith(("crates/observations-bench/", "observations/service/")):
        return Selection(service=frozenset({"shared"}))
    if matches(path, ("bun.lock", "package.json", "host/web/*", "shared/web/*")):
        return Selection(web=WEB, browser=APPS, composed=COMPOSED_BACKENDS)
    if matches(path, ("biome.json", "tools/ci/biome/*", "site/*", "e2e/site.*.ts", *CAPTURE_ONLY)):
        return Selection()
    if path in ("Dockerfile", ".dockerignore"):
        return Selection(composed=COMPOSED_BACKENDS, standalone=STANDALONE)
    if path.startswith(("deploy/", "docker/", "scripts/", "e2e/", "compose.")):
        return sandbox_change(path)
    if path.startswith(
        (
            "tools/ci/",
            "tools/design/",
            "tools/packaging/",
            "tools/profiling/",
            "tools/release/",
            "tools/tests/",
            ".github/workflows/",
            ".github/actions/",
            ".agents/",
            ".semgrep/",
        )
    ) or path in {
        "tools/__init__.py",
        "tools/process.py",
        "tools/workflows.py",
        "tools/repowise.py",
        *GENERATED_DOCUMENTS,
        ".github/dependabot.yml",
        "justfile",
        "mise.toml",
        "pyproject.toml",
        ".editorconfig",
        ".gitattributes",
        ".gitignore",
    }:
        return Selection()
    return None


OWNER_INPUTS = {
    "filament": (
        "compose.filament.yaml",
        "deploy/compose/filament.postgres.yaml",
        "deploy/charts/filament/Caddyfile",
        "e2e/run-standalone.sh",
        "e2e/standalone.yaml",
        "e2e/filament-inventory.ts",
        "e2e/invoice-*.ts",
        "e2e/label-files.ts",
    ),
    "printers": (
        "e2e/printers-protocol.ts",
        "e2e/printers-postgres.yaml",
        "e2e/workshop-without-filament.compose.yaml",
        "e2e/camera-test.compose.yaml",
    ),
    "projects": (
        "e2e/run-projects-standalone.sh",
        "e2e/projects-standalone.yaml",
        "e2e/projects-standalone.Caddyfile",
        "e2e/projects-postgres.yaml",
        "e2e/projects-owner-files.ts",
    ),
}


def sandbox_change(path: str) -> Selection | None:
    """Keep owner-only fixtures separate from the inputs also consumed by the Workshop."""
    for owner, inputs in OWNER_INPUTS.items():
        if matches(path, inputs):
            return Selection(standalone=frozenset({owner}))
    if matches(path, ("e2e/composed*.ts",)):
        return Selection(composed=COMPOSED_BACKENDS)
    if path in ("e2e/owner-database.ts", "e2e/owner-passkey.ts"):
        return Selection(composed=COMPOSED_BACKENDS, standalone=STANDALONE)
    if matches(path, ("e2e/owner-*.ts", "e2e/owner.config.ts")):
        return Selection(standalone=STANDALONE)
    if matches(path, ("compose.yaml", "scripts/*", "deploy/container/*", "deploy/compose/no-projects.yaml")):
        return Selection(composed=COMPOSED_BACKENDS, standalone=frozenset({"printers"}))
    if path == "deploy/compose/managed-clips.yaml":
        return Selection(standalone=frozenset({"printers"}))
    if path == "deploy/compose/postgres.yaml":
        return Selection(composed=COMPOSED_BACKENDS, standalone=frozenset({"printers", "projects"}))
    if path.startswith("docker/"):
        return Selection(composed=COMPOSED_BACKENDS, standalone=frozenset({"printers", "filament"}))
    if matches(path, ("deploy/compose/filament.*.yaml", "deploy/charts/*")):
        return Selection() if checks_for(path) & PACKAGE.keys() else None
    if path.startswith("deploy/compose/"):
        return Selection(composed=COMPOSED_BACKENDS) if checks_for(path) & PACKAGE.keys() else None
    if not path.startswith("e2e/"):
        return None
    shared = Selection(browser=APPS, composed=COMPOSED_BACKENDS)
    if matches(path, ("e2e/server/*", "e2e/compose.yaml")):
        return replace(shared, standalone=frozenset({"printers"}))
    if matches(path, ("e2e/home-assistant/*", "e2e/spool-reading.ts")):
        return replace(shared, standalone=frozenset({"filament"}))
    if path.startswith("e2e/fixtures/inbox/"):
        return replace(shared, standalone=frozenset({"projects"}))
    if matches(
        path,
        (
            "e2e/package.json",
            "e2e/bun.lock",
            "e2e/tsconfig.json",
            "e2e/sign-in.ts",
            "e2e/required.ts",
            "e2e/release-document.ts",
            "e2e/chromium-for-setup.ts",
        ),
    ):
        return replace(shared, standalone=STANDALONE)
    return shared


def path_selection(path: str, consumers: Mapping[str, set[str]]) -> Selection:
    plan = affected(path, consumers)
    if plan is None:
        print(f"Unclassified CI input {path!r}; selecting all checks")
        return FULL
    # Select from each input, before unioning unrelated browser-only and tooling changes.
    standalone = plan.standalone
    if plan.composed and not path.startswith("crates/test-support/"):
        standalone |= (plan.service | plan.web) & STANDALONE
        if path.startswith("crates/prism3d/"):
            standalone |= {"printers"}
        if path.startswith(("host/service/", "crates/host-db/", "crates/identity/", "shared/http/")):
            standalone |= STANDALONE
    if path.startswith("crates/test-support/src/"):
        # The identity fixture is a Host example, so Cargo also builds test-support.
        standalone |= {"projects"}
    return replace(plan, checks=plan.checks | checks_for(path), standalone=standalone)


def visual_change(path: str) -> bool:
    """A full-plan fallback or a contract consumer isn't evidence of a web edit."""
    if matches(path, (COMPONENT_SPEC, *WEB_TESTS, *DOCUMENTATION)):
        return False
    # fnmatch's * spans slashes; don't mistake a service's nested web/ directory for an app.
    match path.split("/", 3):
        case ["apps", _, "web", _]:
            return True
        case _:
            return matches(path, VISUAL_INPUTS)


def select(changed: Sequence[str], consumers: Mapping[str, set[str]]) -> Selection:
    """Select from the tested tree delta; docs skip app jobs and an empty diff runs all."""
    paths = list(filter(None, changed))
    if not paths:
        print("Empty tested-merge diff; selecting all checks")
        return FULL
    selected = [
        path_selection(path, consumers)
        if path.startswith("site/")
        or path in GENERATED_DOCUMENTS
        or matches(path, HELP_PAGES)
        or not matches(path, DOCUMENTATION)
        # Prose skips the app jobs, but what it points at is still checked.
        else Selection(checks=checks_for(path) & {"docs"})
        for path in paths
    ]
    service = frozenset().union(*(plan.service for plan in selected))
    web = frozenset().union(*(plan.web for plan in selected))
    browser = frozenset().union(*(plan.browser for plan in selected))
    composed = COMPOSED_BACKENDS if len(browser) > 1 or any(plan.composed for plan in selected) else ()
    return Selection(
        service,
        web,
        browser,
        composed,
        frozenset().union(*(plan.integration for plan in selected)),
        frozenset().union(*(plan.checks for plan in selected)),
        frozenset().union(*(plan.standalone for plan in selected)),
        visual=any(map(visual_change, paths)),
    )


def write_selection(env: Mapping[str, str]) -> Selection:
    """Compare the tested merge with its base parent and write the selected suites."""
    merge = tested_merge(env)
    command = ["git", "diff", "--no-renames", "--name-only", "-z", merge.base_sha, merge.merge_sha, "--"]
    changed = list(filter(None, output(command).split("\0")))
    selection = select(changed, published_uses(Path.cwd()))
    with Path(env["GITHUB_OUTPUT"]).open("a") as outputs:
        for key, value in selection.outputs().items():
            outputs.write(f"{key}={value}\n")
            print(f"{key}: {value}")
    return selection


def main(argv: Sequence[str]) -> int:
    """Return the exit status for the change filter."""
    del argv

    def write_outputs() -> None:
        write_selection(os.environ)

    return exit_status(write_outputs)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
