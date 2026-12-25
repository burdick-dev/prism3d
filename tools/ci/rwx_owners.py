"""Turn the owner plan into cacheable RWX jobs and a fresh coverage gate."""

import json
import shlex

from tools.ci.changes import Selection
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
    "storage/service",
    "shared/http",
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
    "**/node_modules",
    "shared/web",
]


def rust_tasks(plan: Selection) -> list[Task]:
    if not plan.rust_lanes:
        return []
    owners = shlex.join(sorted(plan.rust_lint))
    tasks: list[Task] = [
        {
            "key": "rust-lint",
            "use": ["selection", "rust-tools"],
            "runner": RUNNER,
            "timeout": "20m",
            "outputs": {"filesystem": False},
            "filter": [*RUST_INPUTS, "rustfmt.toml", "clippy.toml", "tools/ci/ratchet*", "tools/ci/budget.py"],
            "run": (
                f"python3 -B -m tools.ci.rust_owners lint {owners}\n"
                f"python3 -B -m tools.ci.ratchet clippy --owner {owners}"
            ),
        }
    ]
    for lane in sorted(plan.rust_lanes):
        tasks.append(
            {
                "key": f"rust-{lane}",
                # The shared lane explicitly tests the local fallback's floating PostgreSQL tag.
                **({"cache": False} if lane == "shared" else {}),
                "use": ["selection", "rust-tools", "captain"],
                "docker": True,
                "runner": RUNNER,
                "timeout": "35m",
                "env": {"CARGO_PROFILE_TEST_DEBUG": "line-tables-only", "CARGO_INCREMENTAL": "0"},
                "filter": RUST_INPUTS,
                "outputs": {"filesystem": False},
                "run": f'python3 -B -m tools.ci.rust_owners test {lane} "$RWX_ARTIFACTS/rust-inputs" --captain',
            }
        )
    return tasks


def web_tasks(plan: Selection) -> list[Task]:
    if not plan.web:
        return []
    tasks: list[Task] = []
    for owner in sorted(plan.web):
        tasks.append(
            {
                "key": f"web-{owner}",
                "use": ["web-dependencies", "captain"],
                "runner": RUNNER,
                "filter": sorted({*WEB_INPUTS, PATHS[owner]}),
                "outputs": {"filesystem": False},
                "run": f'python3 -B -m tools.ci.web_owners run {owner} "$RWX_ARTIFACTS/web-inputs/{owner}-web" '
                "--captain",
            }
        )
    commands = [
        'python3 -B -m tools.ci.web_owners release "$RWX_ARTIFACTS/web-inputs/release" --captain',
        "bun run build",
        "bun run --filter @prism3d/host build:printers-only",
        "bun run --filter @prism3d/host build",
        "python3 -B -m tools.ci.rwx_results Bun web-release-artifacts bun run test:release-artifacts",
    ]
    if plan.composed or "filament" in plan.web:
        commands.append("python3 -B -m tools.ci.lit_build")
    tasks.append(
        {
            "key": "web-release",
            "use": ["web-dependencies", "captain"],
            "runner": RUNNER,
            "timeout": "20m",
            "outputs": {"filesystem": False},
            "filter": [
                *WEB_INPUTS,
                "apps/*/web",
                "host/web",
                ".gitignore",
                "biome.json",
                "tools/ci/biome",
                "tools/ci/lit_*",
            ],
            "run": "\n".join(commands),
        }
    )
    return tasks


def coverage_task(plan: Selection) -> Task:
    """Mount only the selected raw artifacts, never the producers' target directories."""
    env = {"COVERAGE_OWNERS": json.dumps(plan.coverage), "REPORTS_DIR": "reports"}
    commands = []
    inputs = []
    if plan.rust_lanes:
        commands.append("mkdir rust-inputs")
        for lane in sorted(plan.rust_lanes):
            key = "RUST_" + lane.upper().replace("-", "_")
            env[key] = "${{ tasks.rust-" + lane + ".artifacts.rust-inputs }}"
            commands.append(f'cp -R "${key}/{lane}" rust-inputs/')
        commands.append("python3 -B -m tools.ci.rust_owners report rust-inputs " + shlex.join(sorted(plan.rust_lanes)))
        inputs.append("--rust lcov.info")
    if plan.web:
        commands.append("mkdir web-inputs")
        for owner in [*sorted(plan.web), "release"]:
            key = "WEB_" + owner.upper()
            env[key] = "${{ tasks.web-" + owner + ".artifacts.web-inputs }}"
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
    return {
        "key": "coverage",
        "use": ["selection", "rust-tools"] if plan.rust_lanes else ["selection"],
        "cache": False,
        "runner": RUNNER,
        "env": env,
        "run": "\n".join(commands),
        "outputs": {"filesystem": False, "artifacts": [{"key": "owner-reports", "path": "reports"}]},
    }


def coverage_gate(plan: Selection) -> Task:
    """Recheck the exact tested merge, even when every owner came from cache."""
    return {
        "key": "coverage-gate",
        "use": "selection",
        "cache": False,
        "timeout": "40m",
        "env": {
            "COVERAGE_OWNERS": json.dumps(plan.coverage),
            "REPORTS_DIR": "${{ tasks.coverage.artifacts.owner-reports }}",
            "GITHUB_REPOSITORY": "burdick-dev/prism3d",
            "HEAD_SHA": "${{ init.head-sha }}",
        },
        "run": "GITHUB_SHA=$(git rev-parse HEAD) python3 -B -m tools.ci.coverage.rwx",
        "outputs": {"filesystem": False},
    }
