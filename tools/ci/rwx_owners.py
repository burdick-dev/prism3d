"""Turn the owner plan into cacheable RWX jobs and a fresh coverage gate."""

import json
import shlex

from tools.ci.changes import APPS, Selection
from tools.ci.web_lint import PATHS

Task = dict[str, object]
RUNNER = {"cpus": 4, "memory": "16gb"}
PYTHON = ["tools/__init__.py", "tools/process.py", "tools/ci/__init__.py"]
OWNER_INPUTS = [*PYTHON, ".rwx/benchmark.yml", "tools/ci/rwx_evidence.py"]

# The Rust runner validates Cargo metadata for all packages, including peer tests.
# Projects also compiles the shared inbox fixture into its test binary.
RUST_INPUTS = [
    *OWNER_INPUTS,
    "tools/ci/rust_owners.py",
    "tools/ci/rust_fixtures.py",
    "tools/ci/rust_postgres.py",
    "tools/ci/rust_results.py",
    "tools/ci/rwx_results.py",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo",
    "apps/*/service",
    "crates",
    "host/service",
    "observations/service",
    "storage/service",
    "shared/http",
    "shared/snapshots",
    "shared/home-assistant",
    "e2e/fixtures/inbox",
]
WEB_INPUTS = [
    *OWNER_INPUTS,
    "tools/ci/web_owners.py",
    "tools/ci/rwx_results.py",
    "package.json",
    "bun.lock",
    "apps/*/web/package.json",
    "host/web/package.json",
    "site/package.json",
    "**/node_modules",
    "shared/web",
]


def web_sources(owner: str) -> tuple[str, ...]:
    """An app's Vite build reads both its web workspace and the sibling help tree."""
    if owner in APPS:
        return PATHS[owner], f"apps/{owner}/help"
    return (PATHS[owner],)


def web_dependencies(*, main: bool) -> Task:
    """Install from the same checkout as the web tests, including on lockfile changes."""
    return {
        "key": "main-web-dependencies" if main else "web-dependencies",
        "use": ["main-source" if main else "selection", "bun"],
        "filter": [
            "package.json",
            "bun.lock",
            "apps/*/web/package.json",
            "host/web/package.json",
            "shared/web/package.json",
            "site/package.json",
        ],
        "run": "bun install --frozen-lockfile",
    }


def rust_lint(plan: Selection) -> Task:
    owners = shlex.join(sorted(plan.rust_lint))
    return {
        "key": "rust-lint",
        "use": ["selection", "rust-tools"],
        "runner": RUNNER,
        "timeout": "20m",
        "outputs": {"filesystem": False},
        "filter": [
            *RUST_INPUTS,
            "rustfmt.toml",
            "clippy.toml",
            "tools/ci/ratchet*",
            "tools/ci/budget.py",
            # The ratchet imports the style rules and their token definitions even for Clippy.
            "tools/design/*.py",
        ],
        "run": (
            f"python3 -B -m tools.ci.rust_owners lint {owners}\npython3 -B -m tools.ci.ratchet clippy --owner {owners}"
        ),
    }


def rust_tasks(plan: Selection, *, main: bool = False) -> list[Task]:
    tasks = [rust_lint(plan)] if plan.rust_lanes and not main else []
    prefix = "main-" if main else ""
    report = "" if main else " --captain"
    for lane in sorted(plan.rust_lanes):
        tasks.append(
            {
                "key": f"{prefix}rust-{lane}",
                # The shared lane explicitly tests the local fallback's floating PostgreSQL tag.
                **({"cache": False} if lane == "shared" else {}),
                "use": ["main-source", "rust-tools"] if main else ["selection", "rust-tools", "captain"],
                "docker": True,
                "runner": RUNNER,
                "timeout": "35m",
                "env": {"CARGO_PROFILE_TEST_DEBUG": "line-tables-only", "CARGO_INCREMENTAL": "0"},
                "filter": RUST_INPUTS,
                "outputs": {"filesystem": False},
                "run": f'python3 -B -m tools.ci.rust_owners test {lane} "$RWX_ARTIFACTS/rust-inputs"{report}',
            }
        )
    return tasks


def release_commands(plan: Selection, *, main: bool) -> list[str]:
    """Main only needs the release test LCOV. Builds and publication checks belong to the PR."""
    release = 'python3 -B -m tools.ci.web_owners release "$RWX_ARTIFACTS/web-inputs/release"'
    if main:
        return [release]
    commands = [
        f"{release} --captain",
        "bun run build",
        "bun run --filter @prism3d/host build:printers-only",
        "bun run --filter @prism3d/host build",
        "python3 -B -m tools.ci.rwx_results Bun web-release-artifacts bun run test:release-artifacts",
    ]
    if plan.composed or "filament" in plan.web:
        commands.append("python3 -B -m tools.ci.lit_build")
    return commands


def web_tasks(plan: Selection, *, main: bool = False) -> list[Task]:
    if not plan.web:
        return []
    tasks: list[Task] = []
    prefix = "main-" if main else ""
    dependencies = ["main-web-dependencies"] if main else ["web-dependencies", "captain"]
    report = "" if main else " --captain"
    for owner in sorted(plan.web):
        tasks.append(
            {
                "key": f"{prefix}web-{owner}",
                "use": dependencies,
                "runner": RUNNER,
                "filter": sorted({*WEB_INPUTS, *web_sources(owner)}),
                "outputs": {"filesystem": False},
                "run": f'python3 -B -m tools.ci.web_owners run {owner} "$RWX_ARTIFACTS/web-inputs/{owner}-web"{report}',
            }
        )
    tasks.append(
        {
            "key": f"{prefix}web-release",
            "use": dependencies,
            "runner": RUNNER,
            "timeout": "20m",
            "outputs": {"filesystem": False},
            "filter": [
                *WEB_INPUTS,
                "apps/*/web",
                "apps/*/help",
                "host/web",
                ".gitignore",
                "biome.json",
                "tools/ci/biome",
                "tools/ci/lit_*",
            ],
            "run": "\n".join(release_commands(plan, main=main)),
        }
    )
    return tasks


def pack_commands(plan: Selection, prefix: str, env: dict[str, str]) -> list[str]:
    """Mount only this checkout's selected raw artifacts, never the producers' target directories."""
    commands = []
    inputs = []
    if plan.rust_lanes:
        commands.append("mkdir rust-inputs")
        for lane in sorted(plan.rust_lanes):
            key = "RUST_" + lane.upper().replace("-", "_")
            env[key] = "${{ tasks." + prefix + "rust-" + lane + ".artifacts.rust-inputs }}"
            commands.append(f'cp -R "${key}/{lane}" rust-inputs/')
        commands.append("python3 -B -m tools.ci.rust_owners report rust-inputs " + shlex.join(sorted(plan.rust_lanes)))
        inputs.append("--rust lcov.info")
    if plan.web:
        commands.append("mkdir web-inputs")
        for owner in [*sorted(plan.web), "release"]:
            key = "WEB_" + owner.upper()
            env[key] = "${{ tasks." + prefix + "web-" + owner + ".artifacts.web-inputs }}"
            name = "release" if owner == "release" else f"{owner}-web"
            commands.append(f'cp -R "${key}/{name}" web-inputs/')
        inputs.append("--web-root web-inputs")
    commands.extend(
        [
            'python3 -B -m tools.ci.coverage.reports pack --owners "$COVERAGE_OWNERS" --out "$REPORTS_DIR" '
            + " ".join(inputs),
            "python3 -B -m tools.ci.coverage.reports validate",
        ]
    )
    return commands


def coverage_task(plan: Selection, *, main: bool = False) -> Task:
    prefix = "main-" if main else ""
    source = "main-source" if main else "selection"
    env = {
        "COVERAGE_OWNERS": "all" if main else json.dumps(plan.coverage),
        "REPORTS_DIR": "baseline/reports" if main else "reports",
    }
    commands = pack_commands(plan, prefix, env)
    if main:
        commands.extend(
            [
                "git rev-parse HEAD > baseline/commit",
                "export LC_ALL=C",
                "cd baseline && sha256sum commit reports/*.lcov > checksums",
            ]
        )
    return {
        "key": f"{prefix}coverage",
        "use": [source, "rust-tools"] if plan.rust_lanes else [source],
        "cache": False,
        "runner": RUNNER,
        "env": env,
        "run": "\n".join(commands),
        "outputs": {
            "filesystem": False,
            "artifacts": [{"key": "owner-reports", "path": "baseline" if main else "reports"}],
        },
    }


def coverage_gate(plan: Selection) -> Task:
    """Recheck the exact tested merge, even when every owner came from cache."""
    return {
        "key": "coverage-gate",
        "use": "selection",
        "cache": False,
        "env": {
            "COVERAGE_OWNERS": json.dumps(plan.coverage),
            "REPORTS_DIR": "${{ tasks.coverage.artifacts.owner-reports }}",
            "BASELINE_DIR": "${{ tasks.main-coverage.artifacts.owner-reports }}",
            "HEAD_SHA": "${{ init.head-sha }}",
        },
        "run": "GITHUB_SHA=$(git rev-parse HEAD) python3 -B -m tools.ci.coverage.rwx",
        "outputs": {"filesystem": False},
    }
