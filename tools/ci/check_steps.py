"""Ordered commands for the RWX tool jobs. Each step runs in a separate shell."""

import re
from collections.abc import Mapping
from dataclasses import dataclass

from tools.process import ToolError


@dataclass(frozen=True)
class Step:
    name: str
    command: str
    directory: str = "."


def reported(framework: str, arguments: str) -> str:
    """Keep Captain's suite identifiers stable across changes to the runner."""
    command = "bun test" if framework == "Bun" else "python3 -B -m unittest"
    key = re.sub("[^a-z0-9]+", "-", arguments.split(maxsplit=1)[0].lower())
    return f"python3 -B -m tools.ci.rwx_results {framework} {framework.lower()}-{key} {command} {arguments}"


SCRIPTS = {
    "shell": (
        Step("Check shell scripts", "git ls-files -z -- '*.sh' .agents/prepare .agents/setup | xargs -0 -n 1 sh -n"),
        Step(
            "Lint shell scripts",
            """command -v shellcheck >/dev/null || { sudo apt-get update && sudo apt-get install -y shellcheck; }
git ls-files -z -- '*.sh' .agents/prepare .agents/setup | xargs -0 shellcheck""",
        ),
    ),
    "python": (
        Step(
            "Lint and type-check the tooling",
            """pipx run ruff==0.17.4 check tools
pipx run ruff==0.17.4 format --check tools
pipx run mypy==2.5.0""",
        ),
        Step("Test the tooling", reported("unittest", "discover -s tools -t . -p '*_test.py'")),
    ),
    "source": (Step("Keep file sizes and ratcheted rules within their budget", "python3 -m tools.ci.ratchet source"),),
    "tokens": (Step("Keep the design tokens generated from the Figma export", "python3 -m tools.design.tokens check"),),
    "components": (
        Step("Validate the Figma spec and shrinking budget", "python3 -m tools.design.components check --base HEAD^1"),
    ),
}

PACKAGE = {
    "workshop-package": (Step("Check Workshop Compose and Helm", "python3 -m tools.packaging.workshop"),),
    "filament-package": (Step("Check standalone Filament Compose and Helm", "python3 -m tools.packaging.filament"),),
    "tailscale-package": (
        Step(
            "Check the Tailscale Compose file",
            "docker compose -f compose.yaml -f deploy/compose/tailscale.yaml config --quiet",
        ),
    ),
    "catalog": (
        Step(
            "Build the catalog stage with FILAMENT_CATALOG_REFERENCE naming another catalog",
            "python3 -m tools.packaging.catalog_override",
        ),
    ),
    "project-storage": (
        Step("Check packaged Projects Storage boundaries", "python3 -m tools.packaging.project_storage"),
    ),
    "project-search": (Step("Check private SearXNG transport", "python3 -m tools.packaging.project_search"),),
}

BIOME_INPUTS = {"biome-config", "browser-tooling", "catalog-script", "site"}
BIOME = Step("Lint selected owner and tooling paths with the root Biome configuration", "python3 -m tools.ci.web_lint")
ACTIONLINT = "rhysd/actionlint@sha256:ef8299f97635c4c30e2298f48f30763ab782a4ad2c95b744649439a039421e36"
API_COMPATIBILITY = r"""test "$(git rev-parse HEAD^2)" = "$HEAD_SHA"
archive=oasdiff_1.46.0_linux_amd64.tar.gz
download="$RUNNER_TEMP/$archive"
curl --fail --silent --show-error --location \
  "https://github.com/oasdiff/oasdiff/releases/download/v1.46.0/$archive" \
  --output "$download"
echo "f426537c8798109d096d2b72e63b02bfcc1de03f3b732c215032b872f76b39c9  $download" | sha256sum --check
tar -xzf "$download" -C "$RUNNER_TEMP" oasdiff
export PATH="$RUNNER_TEMP:$PATH"
"""

LINT = {
    "workflows": (Step("Check workflows", f'docker run --rm -v "$PWD:/repo" --workdir /repo {ACTIONLINT} -color'),),
    "biome-config": (Step("Test the custom Biome rules", reported("unittest", "tools.ci.tests.biome_plugins_test")),),
    "timeouts": (
        Step(
            "Check named Rust timeout policy",
            """bunx --no-install ast-grep test --config tools/ci/ast-grep/sgconfig.yml --skip-snapshot-tests
bunx --no-install ast-grep scan --config tools/ci/ast-grep/sgconfig.yml apps/projects/service/src/discover""",
        ),
    ),
    "queries": (
        Step(
            "Keep data-owner queries in the query builder",
            "bunx --no-install ast-grep test --config tools/ci/ast-grep/owner-queries/sgconfig.yml "
            "--skip-snapshot-tests\n"
            "bunx --no-install ast-grep scan --config tools/ci/ast-grep/owner-queries/sgconfig.yml",
        ),
    ),
    "help": (Step("Check the help pages every app ships (ADR 0030)", "bun run check:help"),),
    "site": (
        Step(
            "Check, build and test the static site",
            "bun run check:site\nbun run build:site\n" + reported("Bun", "site/__tests__"),
        ),
    ),
    "api": (
        Step(
            "Lint the public filament API's and the Spoolman-compatible API's documents (ADR 0021, ADR 0014)",
            "bun run api:lint",
        ),
        Step(
            "Test the API documents' lint rules, and the Spoolman document against Spoolman and its clients",
            reported("Bun", "apps/filament/service/api"),
        ),
        Step(
            "Reject breaking changes to the versioned public APIs",
            API_COMPATIBILITY
            + reported("unittest", "tools.ci.tests.openapi_compatibility_test")
            + "\npython3 -m tools.ci.openapi_compatibility --base HEAD^1",
        ),
    ),
    "catalog-script": (Step("Test the catalog build script", reported("Bun", "scripts")),),
    "browser-tooling": (
        Step("Test browser tooling", reported("Bun", "e2e/benchmarks e2e/apps/__tests__")),
        Step("Type-check the behavioral tests", "bun install --frozen-lockfile\nbunx tsc --noEmit -p .", "e2e"),
    ),
}

JOBS: dict[str, Mapping[str, tuple[Step, ...]]] = {"scripts": SCRIPTS, "package": PACKAGE, "lint": LINT}


def selected_steps(job: str, checks: set[str], web: bool) -> list[Step]:
    steps = [step for check, group in JOBS[job].items() if check in checks for step in group]
    if job == "lint" and (web or checks & BIOME_INPUTS):
        # Lint the union of selected paths once, after actionlint and before any Bun tests.
        steps.insert(1 if "workflows" in checks else 0, BIOME)
    if not steps:
        raise ToolError(f"No checks for selected RWX task {job}")
    return steps
