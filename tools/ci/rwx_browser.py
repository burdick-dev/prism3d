"""Plan RWX tasks for isolated Chromium and the disposable Docker workshop."""

import shlex

from tools.ci.changes import APPS, Selection
from tools.ci.rwx_owners import PYTHON, web_sources
from tools.e2e.hosted import PRINTERS_PUBLICATIONS
from tools.e2e.rwx_images import composed_receipts, image_tasks, sandbox_task
from tools.process import ToolError

CHROMIUM = "cd e2e || exit 1\nbun install --frozen-lockfile\nbunx playwright install --with-deps chromium"


def _playwright(app: str, config: str, *options: str) -> str:
    suite = f"browser-{app}-{config.removesuffix('.config.ts').replace('.', '-')}"
    command = ("bunx", "playwright", "test", "-c", config, "--workers=2", *options)
    return shlex.join(("python3", "-B", "-m", "tools.ci.rwx_results", "Playwright", suite, *command))


def _app_task(app: str) -> dict[str, object]:
    if app not in APPS:
        raise ToolError(f"unknown browser app: {app}")

    inputs = [
        *PYTHON,
        "tools/ci/rwx_results.py",
        "package.json",
        "bun.lock",
        "apps/*/web/package.json",
        "site/package.json",
        "**/node_modules",
        "shared/web",
        "host/web",
        *web_sources(app),
        "e2e",
    ]
    commands = ['bun run --cwd "apps/$PRISM3D_BROWSER_APP/web" build']
    if app == "production":
        commands.append("PRISM3D_BARE_APP=production bun run --filter @prism3d/host build")
    commands.append(_playwright(app, "apps.config.ts"))
    if app == "printers":
        # The inventory also reports Production, which has no mapped controls or isolated route.
        inputs.append("apps/production/web/manifest.json")
    if app == "filament":
        inputs.append("crates/filament/tests/fixtures/invoices")
        commands.extend(["bun run --filter @prism3d/host build", _playwright(app, "bare-host.filament.config.ts")])
    if app == "settings":
        commands.append(_playwright(app, "contracts.config.ts", "--project=*-settings-stand-in"))
    elif app in ("filament", "printers", "projects"):
        # The contribution tests mount the real Settings publication alongside the owner or stand-in.
        inputs.extend(web_sources("settings"))
        commands.append(_playwright(app, "contracts.config.ts", f"--project={app}-*"))
    return {
        "key": f"browser-{app}",
        "use": ["web-dependencies", "e2e-dependencies", "captain"],
        # Chromium's host packages come from mutable APT repositories.
        "cache": False,
        "filter": inputs,
        "env": {"PRISM3D_BROWSER_APP": app},
        "run": "\n".join(commands),
        "outputs": {"filesystem": False},
    }


def _printers_web() -> dict[str, object]:
    """Both fresh engines mount the same Printers-only release, not the bundled Workshop UI."""
    return {
        "key": "printers-web",
        "use": ["web-dependencies"],
        "filter": [
            "package.json",
            "bun.lock",
            "apps/*/web/package.json",
            "site/package.json",
            "**/node_modules",
            *(path for app in PRINTERS_PUBLICATIONS for path in web_sources(app)),
            "host/web",
            "shared/web",
            *PYTHON,
            "tools/e2e/*.py",
            "tools/packaging/__init__.py",
            "tools/packaging/checks.py",
        ],
        "run": "python3 -B -m tools.e2e.hosted printers-web",
        "outputs": {"filesystem": {"filter": {"workspace": ["host/web/dist-release/printers-only"]}}},
    }


def visual_tasks(base: str) -> list[dict[str, object]]:
    """Cache main's pixels together with the Chromium and font installation that produced them."""
    return [
        {
            # Keep the merge's .git out of the render cache key, not out of the export.
            "key": "visual-source",
            "use": "selection",
            "cache": False,
            "env": {"MAIN_SHA": base},
            "run": "sh e2e/run-visual.sh export",
            "outputs": {"filesystem": {"filter": ["target/visual/main.zip"]}},
        },
        {
            "key": "visual-base",
            "use": ["visual-source", "bun"],
            "env": {"MAIN_SHA": base},
            "filter": [
                "target/visual/main.zip",
                *PYTHON,
                "tools/e2e/*.py",
                "tools/packaging/__init__.py",
                "tools/packaging/checks.py",
                "e2e",
                "apps/filament/web/src/*/__tests__/fixtures.ts",
                "host/web/src/release-manifest.ts",
            ],
            # Inherit the browser and its system dependencies, never just images from another environment.
            "run": f"({CHROMIUM})\nsh e2e/run-visual.sh base",
            "outputs": {"filesystem": {"filter": ["target/visual/before", "e2e/node_modules"]}},
        },
        {
            "key": "visual-report",
            "use": ["web-dependencies", "visual-base"],
            "cache": False,
            "env": {"MAIN_SHA": base},
            "run": "sh e2e/run-visual.sh report",
            "outputs": {
                "filesystem": False,
                "artifacts": [{"key": "visual-report", "path": "target/visual/report"}],
            },
        },
    ]


def browser_tasks(plan: Selection, base: str = "origin/main") -> list[dict[str, object]]:
    """Share Chromium setup without making Compose wait for the web workspace."""
    if not plan.browser and not plan.sandboxes:
        return []
    return [
        {
            "key": "e2e-dependencies",
            "use": ["selection", "bun"],
            "filter": ["e2e/package.json", "e2e/bun.lock"],
            # Playwright also installs system packages from mutable APT repositories.
            "cache": False,
            "run": CHROMIUM,
        },
        *(visual_tasks(base) if plan.visual else []),
        *(_app_task(app) for app in sorted(plan.browser)),
        *([_printers_web()] if "printers" in plan.standalone else []),
        *(image_tasks(plan.sandboxes) if plan.sandboxes else []),
        *(sandbox_task(suite) for suite in plan.sandboxes),
        *([composed_receipts()] if plan.composed else []),
    ]
