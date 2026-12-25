"""Plan RWX tasks for isolated Chromium and the disposable Docker workshop."""

import shlex

from tools.ci.changes import APPS, COMPOSED_BACKENDS, Selection
from tools.process import ToolError


def _playwright(config: str, *options: str) -> str:
    command = ("bunx", "playwright", "test", "-c", config, "--workers=2", *options)
    return f"(cd e2e && {shlex.join(command)})"


def _app_task(app: str) -> dict[str, object]:
    if app not in APPS:
        raise ToolError(f"unknown browser app: {app}")

    inputs = [
        "package.json",
        "bun.lock",
        "apps/*/web/package.json",
        "**/node_modules",
        "shared/web",
        "host/web",
        f"apps/{app}/web",
        "e2e",
    ]
    commands = ['bun run --cwd "apps/$PRISM3D_BROWSER_APP/web" build']
    if app == "production":
        commands.append("PRISM3D_BARE_APP=production bun run --filter @prism3d/host build")
    commands.append(_playwright("apps.config.ts"))
    if app == "filament":
        inputs.append("crates/filament/tests/fixtures/invoices")
        commands.extend(["bun run --filter @prism3d/host build", _playwright("bare-host.filament.config.ts")])
    if app == "settings":
        commands.append(_playwright("contracts.config.ts", "--project=*-settings-stand-in"))
    elif app != "production":
        # The contribution tests mount the real Settings publication alongside the owner or stand-in.
        inputs.append("apps/settings/web")
        commands.append(_playwright("contracts.config.ts", f"--project={app}-*"))
    return {
        "key": f"browser-{app}",
        "use": ["web-dependencies", "e2e-dependencies"],
        "filter": inputs,
        "env": {"PRISM3D_BROWSER_APP": app},
        "run": "\n".join(commands),
        "outputs": {"filesystem": False},
    }


def _composed_task(backend: str) -> dict[str, object]:
    if backend not in COMPOSED_BACKENDS:
        raise ToolError(f"unknown composed backend: {backend}")
    suite = f"composed-{backend}"
    return {
        "key": suite,
        "use": "e2e-dependencies",
        # No prebuilt project: the sandbox builds and removes its own images, including on failure.
        "docker": True,
        "cache": False,
        "outputs": {"filesystem": False},
        "runner": {"cpus": 4, "memory": "16gb"},
        "timeout": "60m",
        "run": shlex.join(("python3", "-B", "-m", "tools.e2e.sandbox", suite)),
    }


def browser_tasks(plan: Selection) -> list[dict[str, object]]:
    """Share Chromium setup without making Compose wait for the web workspace."""
    if not plan.browser and not plan.composed:
        return []
    return [
        {
            "key": "e2e-dependencies",
            "use": ["selection", "bun"],
            "filter": ["e2e/package.json", "e2e/bun.lock"],
            # Playwright also installs system packages from mutable APT repositories.
            "cache": False,
            "run": "cd e2e || exit 1\nbun install --frozen-lockfile\nbunx playwright install --with-deps chromium",
        },
        *(_app_task(app) for app in sorted(plan.browser)),
        *(_composed_task(backend) for backend in plan.composed),
    ]
