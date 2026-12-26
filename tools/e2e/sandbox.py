"""Run one browser suite against its own disposable Compose sandbox. Builds images and starts containers.

Any number of checkouts can do this at once on one Docker engine. Images build in parallel, then the
sandboxes take turns. Each run has a new project name and unused host ports, and removes its containers,
volumes and images afterwards, also when it fails.
"""

import base64
import json
import os
import re
import secrets
import signal
import socket
import sys
import time
from collections.abc import Callable, Mapping, Sequence
from contextlib import ExitStack
from dataclasses import dataclass, field, replace
from pathlib import Path

from tools.e2e import screenshots
from tools.packaging.checks import exit_on_signals
from tools.process import ROOT, ToolError, exit_status, run

E2E = ROOT / "e2e"
CODE = re.compile(r"Setup code: ([A-Z0-9-]+)")
# Bound, never listened on, while a sandbox is up. Two suites testing at once slow each other enough to
# fail, and Home Assistant fixes the ingress suite's network address. The kernel frees the port however
# the process ends, and unlike a lock file it does not depend on TMPDIR.
TURN_PORT = 18082
TURN_WAIT = 30 * 60


@dataclass(frozen=True)
class Suite:
    """A sandbox's Compose files and what its browser tests need to know about it."""

    files: tuple[str, ...]
    # Variables that each get an unused host port.
    ports: tuple[str, ...] = ()
    # Values to set once the ports are known, as templates over them.
    environment: Mapping[str, str] = field(default_factory=dict)
    secrets: tuple[str, ...] = ()
    # The variable the tests read the setup code from, and the service that prints it.
    setup_code: tuple[str, str] | None = None
    config: str = "playwright.config.ts"
    prebuilt_services: tuple[str, ...] = ()
    # Dual-engine owners add database infrastructure, never different scenarios.
    postgres_overlay: str | None = None


BUNDLED = Suite(
    files=("compose.yaml", "e2e/compose.yaml"),
    ports=("PRISM3D_E2E_PORT", "PRISM3D_E2E_MOCKS_PORT"),
    environment={"PRISM3D_PUBLIC_URL": "http://localhost:{PRISM3D_E2E_PORT}"},
)
COMPOSED = replace(
    BUNDLED,
    environment={
        **BUNDLED.environment,
        "PROJECT_DISCOVER_KEY": "",
        "PROJECT_SERPER_ENABLED": "false",
    },
    config="composed.config.ts",
    # Keep the other scenarios' sessions valid across a process restart in this run only.
    secrets=("PRISM3D_SESSION_KEY",),
    setup_code=("PRISM3D_E2E_COMPOSED_SETUP_CODE", "prism3d"),
    prebuilt_services=("prism3d", "workshop-schema", "projects", "mocks"),
)
COMPOSED_POSTGRES = replace(COMPOSED, files=("compose.yaml", "deploy/compose/postgres.yaml", "e2e/compose.yaml"))
COMPOSED_MIXED = replace(COMPOSED, files=("compose.yaml", "e2e/mixed-postgres.yaml", "e2e/compose.yaml"))
COMPOSED_IMAGE_PROJECT = "PRISM3D_E2E_COMPOSED_IMAGE_PROJECT"
REDUCED = replace(COMPOSED, config="reduced-release.config.ts", setup_code=None)
SUITES = {
    "bundled": BUNDLED,
    "screenshots": replace(
        BUNDLED,
        files=(*BUNDLED.files, "e2e/screenshots.yaml"),
        ports=(*BUNDLED.ports, "PRISM3D_CAPTURE_PORT"),
        environment={
            **BUNDLED.environment,
            "PW_TEST_CONNECT_WS_ENDPOINT": "ws://127.0.0.1:{PRISM3D_CAPTURE_PORT}/",
            "PW_TEST_CONNECT_EXPOSE_NETWORK": "<loopback>",
        },
        prebuilt_services=COMPOSED.prebuilt_services,
        config="site.capture.config.ts",
    ),
    "composed": COMPOSED,
    "composed-postgres": COMPOSED_POSTGRES,
    "composed-mixed": COMPOSED_MIXED,
    "usb": Suite(
        files=(*BUNDLED.files, "e2e/camera-test.compose.yaml"),
        ports=BUNDLED.ports,
        environment={**BUNDLED.environment, "PRISM3D_E2E_USB_PATTERN": "true"},
    ),
    "without-projects": replace(
        REDUCED,
        files=(*BUNDLED.files, "deploy/compose/no-projects.yaml"),
        prebuilt_services=("prism3d", "workshop-schema", "mocks"),
    ),
    "without-workflow": replace(
        REDUCED,
        # The Projects volume override must precede the browser inbox mount.
        files=("compose.yaml", "deploy/compose/no-workflow.yaml", "e2e/compose.yaml"),
    ),
    "printers": Suite(
        files=(
            *BUNDLED.files,
            "deploy/compose/no-projects.yaml",
            "deploy/compose/managed-clips.yaml",
            "e2e/camera-test.compose.yaml",
            "e2e/workshop-without-filament.compose.yaml",
        ),
        ports=BUNDLED.ports,
        environment={**BUNDLED.environment, "PRISM3D_E2E_USB_PATTERN": "true"},
        setup_code=("PRINTERS_SETUP_CODE", "prism3d"),
        config="owner.config.ts",
        prebuilt_services=("prism3d", "workshop-schema", "mocks"),
        postgres_overlay="e2e/printers-postgres.yaml",
    ),
    "standalone": Suite(
        files=("compose.filament.yaml", "e2e/standalone.yaml"),
        ports=("FILAMENT_STANDALONE_PORT",),
        environment={
            "FILAMENT_STANDALONE_PUBLIC_URL": "http://localhost:{FILAMENT_STANDALONE_PORT}",
            "FILAMENT_STANDALONE_PROVIDERS_FILE": "",
            "FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE": "false",
        },
        secrets=("FILAMENT_STANDALONE_SESSION_KEY",),
        setup_code=("FILAMENT_SETUP_CODE", "filament"),
        config="standalone.config.ts",
        prebuilt_services=("filament",),
        postgres_overlay="deploy/compose/filament.postgres.yaml",
    ),
    "projects": Suite(
        files=("e2e/projects-standalone.yaml",),
        ports=("PROJECTS_E2E_PORT",),
        secrets=("PROJECTS_E2E_SESSION_KEY",),
        setup_code=("PROJECTS_SETUP_CODE", "identity-host"),
        config="projects-standalone.config.ts",
        prebuilt_services=("identity-host", "projects"),
        postgres_overlay="e2e/projects-postgres.yaml",
    ),
    "ingress": Suite(
        files=("compose.filament.yaml", "e2e/standalone.yaml", "e2e/ingress.yaml"),
        environment={
            # Compose interpolates the base file before applying !reset in the overlay.
            "FILAMENT_STANDALONE_PROVIDERS_FILE": "",
            "FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE": "false",
        },
        secrets=("SUPERVISOR_TOKEN", "FILAMENT_STANDALONE_SESSION_KEY"),
        config="ingress.config.ts",
    ),
}
USAGE = f"Usage: python3 -m tools.e2e.sandbox {'|'.join(SUITES)} [--engine sqlite|postgres] [PLAYWRIGHT_ARGUMENT...]"


def select_engine(suite: Suite, engine: str | None) -> Suite:
    if suite.postgres_overlay is None:
        if engine is not None:
            raise ToolError("This sandbox does not support --engine")
        return suite
    if engine is None:
        engine = "sqlite"
    if engine not in ("sqlite", "postgres"):
        raise ToolError("--engine requires sqlite or postgres")
    return replace(
        suite,
        files=(*suite.files, suite.postgres_overlay) if engine == "postgres" else suite.files,
        environment={**suite.environment, "PRISM3D_E2E_ENGINE": engine},
    )


def project_name(suite: str) -> str:
    return f"prism3d-e2e-{suite}-{secrets.token_hex(4)}"


def unused_ports(count: int) -> list[int]:
    """Distinct loopback ports nothing is using. Hold them all until the last is known."""
    held = [socket.socket() for _ in range(count)]
    try:
        for each in held:
            each.bind(("127.0.0.1", 0))
        return [int(each.getsockname()[1]) for each in held]
    finally:
        for each in held:
            each.close()


def published(suite: Suite, ports: Sequence[int]) -> dict[str, str]:
    """The port variables, and the values that depend on them."""
    chosen = {name: str(port) for name, port in zip(suite.ports, ports, strict=True)}
    return chosen | {name: value.format(**chosen) for name, value in suite.environment.items()}


def setup_code(log: str) -> str | None:
    """The last code the service printed: it prints another when it restarts."""
    codes = CODE.findall(log)
    return codes[-1] if codes else None


def take_turn(
    place: socket.socket, port: int = TURN_PORT, wait: float = TURN_WAIT, pause: Callable[[float], None] = time.sleep
) -> None:
    """Hold the one place on this machine until the socket closes, waiting for another run to give it up."""
    deadline = time.monotonic() + wait
    waiting = False
    while True:
        try:
            place.bind(("127.0.0.1", port))
            return
        except OSError as busy:
            if time.monotonic() >= deadline:
                raise ToolError(f"another sandbox still holds 127.0.0.1:{port} after {wait:.0f}s") from busy
        if not waiting:
            print("Waiting for another sandbox to finish", flush=True)
            waiting = True
        pause(2)


class Sandbox:
    """One suite in its own Compose project."""

    def __init__(self, name: str, image: str | None, engine: str | None = None) -> None:
        self.suite = select_engine(SUITES[name], engine)
        self.project = project_name(name)
        self.image = image
        # The tests find containers by project name. Another workshop's Compose settings must not apply.
        ambient = {key: value for key, value in os.environ.items() if not key.startswith("COMPOSE_")}
        generated = {key: base64.b64encode(secrets.token_bytes(32)).decode() for key in self.suite.secrets}
        # Compose reads every variable even to build, and refuses port 0. start() chooses the real ports.
        placeholders = published(self.suite, range(1, len(self.suite.ports) + 1))
        self.env = ambient | generated | placeholders | {"COMPOSE_PROJECT_NAME": self.project}

    def compose(self, *arguments: str, capture: bool = False, check: bool = True) -> str:
        files = [part for name in self.suite.files for part in ("-f", name)]
        command = ["docker", "compose", "--env-file", "/dev/null", "-p", self.project, *files, *arguments]
        return run(command, cwd=ROOT, env=self.env, capture=capture, check=check).stdout or ""

    def build(self) -> None:
        if self.suite.prebuilt_services and (source := self.env.get(COMPOSED_IMAGE_PROJECT)):
            # Hosted Bake loaded exact-candidate images under its own Compose project.
            # Give this run its own tags so cleanup never removes the source tags.
            if not re.fullmatch(r"prism3d-e2e-images-[a-z0-9-]+", source):
                raise ToolError(f"{COMPOSED_IMAGE_PROJECT} must name a prism3d-e2e-images-* build project")
            self.tag_images(source)
        elif self.image:
            # A local standalone or ingress run can reuse its own Filament build.
            run(["docker", "tag", "--", self.image, f"{self.project}-filament"], env=self.env)
        else:
            self.compose("build")

    def tag_images(self, source: str) -> None:
        for service in self.suite.prebuilt_services:
            run(["docker", "tag", "--", f"{source}-{service}", f"{self.project}-{service}"], env=self.env)

    def build_inputs(self) -> dict[str, object]:
        """Only runtime settings may differ when a reduced release reuses the full Workshop build."""
        services = json.loads(self.compose("config", "--format", "json", capture=True))["services"]
        return {name: service["build"] for name, service in services.items() if "build" in service}

    def start(self) -> None:
        # Building can take minutes. Choose ports only now, so that nothing else takes them meanwhile.
        self.env |= published(self.suite, unused_ports(len(self.suite.ports)))
        try:
            self.compose("up", "--no-build", "-d", "--wait")
        except ToolError:
            self.explain()
            raise
        if self.suite.setup_code:
            variable, service = self.suite.setup_code
            code = setup_code(self.compose("logs", "--no-color", service, capture=True))
            if code is None:
                raise ToolError(f"{service} printed no setup code")
            self.env[variable] = code

    def explain(self) -> None:
        """Show why it failed: removing the sandbox removes the evidence."""
        self.compose("ps", "--all", check=False)
        self.compose("logs", "--no-color", "--tail", "40", check=False)

    def test(self, arguments: Sequence[str]) -> None:
        private = {*self.suite.secrets, "FILAMENT_E2E_IMAGE", COMPOSED_IMAGE_PROJECT}
        env = {key: value for key, value in self.env.items() if key not in private}
        run(["bunx", "playwright", "test", "-c", self.suite.config, *arguments], cwd=E2E, env=env)

    def remove(self) -> None:
        # A second interrupt must not leave half a sandbox behind.
        for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            signal.signal(number, signal.SIG_IGN)
        self.compose("down", "--volumes", "--rmi", "local", "--remove-orphans", "--timeout", "2")


def start_reduced(workshop: Sandbox, cleanup: ExitStack) -> None:
    """Reuse only image tags. Each omission profile gets fresh databases, issuer, ports and key."""
    # Insert the same database overlay before either omission overlay can remove services.
    overlays = workshop.suite.files[1:-1]
    builds = workshop.build_inputs()
    for name in ("without-projects", "without-workflow"):
        reduced = Sandbox(name, None)
        base, *files = reduced.suite.files
        reduced.suite = replace(reduced.suite, files=(base, *overlays, *files))
        if reduced.build_inputs() != {key: builds[key] for key in reduced.suite.prebuilt_services}:
            raise ToolError(f"{name} needs different images from the full Workshop")
        cleanup.callback(reduced.remove)
        print(f"Sandbox {reduced.project}", flush=True)
        reduced.tag_images(workshop.project)
        reduced.start()
        prefix = "PRISM3D_E2E_" + name.upper().replace("-", "_")
        workshop.env[f"{prefix}_PROJECT"] = reduced.project
        workshop.env[f"{prefix}_PORT"] = reduced.env["PRISM3D_E2E_PORT"]


def run_sandbox(sandbox: Sandbox, arguments: Sequence[str]) -> None:
    print(f"Sandbox {sandbox.project}", flush=True)
    # The place outlives the sandbox: the next run may start only once this one's network is gone.
    with socket.socket() as place, ExitStack() as cleanup:
        cleanup.callback(sandbox.remove)
        sandbox.build()
        take_turn(place)
        sandbox.start()
        if sandbox.suite.config == COMPOSED.config and "--config" not in arguments:
            start_reduced(sandbox, cleanup)
        sandbox.test(arguments)


def run_browser(name: str, sandbox: Sandbox, arguments: Sequence[str]) -> None:
    """The capture suite supplies its own browser and always runs the complete set."""
    if name != "screenshots":
        run(["bunx", "playwright", "install", "chromium"], cwd=E2E)
        run_sandbox(sandbox, arguments)
        return
    # The hosted reporter may change output format but not test selection.
    write = list(arguments) == ["--write"]
    if arguments and not write and list(arguments) != ["--reporter=line,json"]:
        raise ToolError("Usage: sh e2e/run-screenshots.sh [--write]")
    run_sandbox(sandbox, [] if write else arguments)
    screenshots.finish(ROOT, write=write)


def check(name: str, arguments: Sequence[str]) -> None:
    engine = None
    if arguments and arguments[0] == "--engine":
        if len(arguments) < 2:
            raise ToolError(USAGE)
        engine, arguments = arguments[1], arguments[2:]
    uses_image = name in ("standalone", "ingress")
    sandbox = Sandbox(name, os.environ.get("FILAMENT_E2E_IMAGE") if uses_image else None, engine)
    if name == "printers":
        distribution = os.environ.get("PRISM3D_E2E_PRINTERS_DIST")
        if not distribution or not (Path(distribution) / "index.html").is_file():
            raise ToolError("Set PRISM3D_E2E_PRINTERS_DIST to the built Printers-only web output")
    exit_on_signals()
    run(["bun", "install", "--frozen-lockfile"], cwd=E2E)
    run_browser(name, sandbox, arguments)


def main(argv: Sequence[str]) -> int:
    if not argv or argv[0] not in SUITES:
        print(USAGE, file=sys.stderr)
        return 2
    return exit_status(lambda: check(argv[0], argv[1:]))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
