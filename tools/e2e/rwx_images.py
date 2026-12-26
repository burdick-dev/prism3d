"""Cache BuildKit inputs on RWX without saving a Docker daemon or a running sandbox."""

import shlex
from collections.abc import Sequence

from tools.e2e.hosted import COMPOSED_BACKENDS, sandbox_args
from tools.e2e.sandbox import COMPOSED_IMAGE_PROJECT, SUITES

# Keep the caches outside both the checkout and the Docker build contexts.
CACHE_ROOT = "/opt/prism3d-e2e"
BUILDER = "moby/buildkit@sha256:806a47f64ca083ba5729962932a9a5221cce2caf09948e20e671161835091f0c"
PLUGINS = {
    "docker-compose": (
        "https://github.com/docker/compose/releases/download/v5.5.0/docker-compose-linux-x86_64",
        "c57ab918abd5b05ca7e7d0f275875dd1330a695074f309dc9eab1b49efafcd4b",
    ),
    "docker-buildx": (
        "https://github.com/docker/buildx/releases/download/v0.37.2/buildx-v0.37.2.linux-amd64",
        "982ca20490b45ed1ec8d99795974d3d874a358f75938c9c237305010e6b7e548",
    ),
}
BUILDX = (
    "set -eo pipefail",
    f"builder=$(docker buildx create --driver docker-container --driver-opt image={BUILDER})",
    "trap 'docker buildx rm \"$builder\"' EXIT",
    'export BUILDX_BUILDER="$builder"',
)
BUILD = ["Dockerfile", ".dockerignore"]
MANIFESTS = [
    *BUILD,
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "crates/*/Cargo.toml",
    "shared/*/Cargo.toml",
    "host/service/Cargo.toml",
    "observations/service/Cargo.toml",
    "apps/*/service/Cargo.toml",
    "storage/service/Cargo.toml",
]

# Match the Dockerfile's COPY boundaries. The final Bake uses the *full* checkout;
# a missed input here is a BuildKit miss, never permission to run a stale image.
STAGES = {
    "rust-source": MANIFESTS,
    "printer-rust": [
        *MANIFESTS,
        "crates/{prism3d,host-db,identity,ai,home-assistant,filament,contracts}",
        "apps/{filament,printers,production}/service",
        "host/service",
        "shared/snapshots",
        "shared/http",
        "shared/home-assistant",
        "storage/service",
        "!crates/*/tests",
        "!apps/filament/service/api",
        "!host/service/tests",
        "!apps/*/service/tests",
        "!storage/service/tests",
        "!shared/snapshots/tests",
    ],
    "filament-rust": [
        *MANIFESTS,
        "apps/filament/service",
        "crates/{host-db,identity,ai,home-assistant,filament,contracts}",
        "host/service",
        "shared/snapshots",
        "shared/http",
        "shared/home-assistant",
        "storage/service",
        "!crates/*/tests",
        "!apps/filament/service/api",
        "!apps/filament/service/tests",
        "!storage/service/tests",
        "!shared/snapshots/tests",
    ],
    "projects-fixture-rust": [
        *MANIFESTS,
        "crates/{host-db,identity,ai,home-assistant,filament,contracts,test-support}",
        "host/service",
        "shared/snapshots",
        "shared/http",
        "shared/home-assistant",
        "storage/service",
        "apps/printers/service/migrations/postgres",
        "!crates/*/tests",
        "!host/service/tests",
        "!storage/service/tests",
        "!shared/snapshots/tests",
    ],
    "project-rust": [
        *MANIFESTS,
        "apps/projects/service",
        "crates/contracts",
        "shared/snapshots",
        "storage/service",
        "!apps/projects/service/tests",
        "!crates/contracts/tests",
        "!storage/service/tests",
        "!shared/snapshots/tests",
    ],
    "web": [
        *BUILD,
        "package.json",
        "bun.lock",
        "apps/*/web",
        "apps/*/help",
        "host/web",
        "shared/web",
        "site/package.json",
    ],
    "mocks": ["e2e/server"],
}

# The selected Compose services determine which caches to export and import.
SERVICE_STAGES = {
    "prism3d": ("printer-rust", "web"),
    "workshop-schema": ("printer-rust", "web"),
    "mocks": ("mocks",),
    "filament": ("filament-rust", "web"),
    "projects": ("project-rust", "web"),
    "identity-host": ("projects-fixture-rust", "web"),
}


def stages_for(suite: str) -> list[str]:
    services = SUITES[sandbox_args(suite)[0]].prebuilt_services
    return sorted({stage for service in services for stage in SERVICE_STAGES[service]})


def assembly_cli() -> dict[str, object]:
    """RWX's bundled Compose lacks build --print. Pin both sides of the Bake handoff."""
    directory = f"{CACHE_ROOT}/cli/cli-plugins"
    commands = ["set -eu", f'sudo install -d -o "$(id -u)" {directory}', f"cd {directory}"]
    for binary, (url, digest) in PLUGINS.items():
        commands.extend(
            [f"curl -fsSL {url} -o {binary}", f"echo '{digest}  {binary}' | sha256sum -c -", f"chmod +x {binary}"]
        )
    return {
        "key": "image-cli",
        "use": "selection",
        "filter": [],
        "outputs": {"filesystem": {"filter": {"workspace": [], "system": [directory]}}},
        "run": "\n".join(commands),
    }


def image_tasks(suites: Sequence[str]) -> list[dict[str, object]]:
    """Share the manifest build; build selected binaries, web and mocks independently."""
    # BuildKit will validate FROM again during assembly. Refresh the producers too
    # when a floating builder tag advances, instead of taking that miss on every PR.
    tasks: list[dict[str, object]] = [
        assembly_cli(),
        {
            "key": "image-bases",
            "use": "selection",
            "filter": [],
            "docker": True,
            "cache": False,
            "outputs": {"filesystem": False},
            # Older Buildx versions ignore the digest template and print unordered annotations.
            "run": (
                "set -eo pipefail\n"
                'docker buildx imagetools inspect --raw rust:1-bookworm | sha256sum > "$RWX_VALUES/rust"\n'
                'docker buildx imagetools inspect --raw oven/bun:1 | sha256sum > "$RWX_VALUES/bun"'
            ),
        },
    ]
    required = {stage for suite in suites for stage in stages_for(suite)}
    for stage in ["rust-source", *sorted(required)]:
        inputs = STAGES[stage]
        uses_deps = stage.endswith("-rust")
        destination = f"{CACHE_ROOT}/{stage}"
        build = ["docker", "buildx", "build", "--progress=plain", "--output=type=cacheonly"]
        if uses_deps:
            build.append(f"--cache-from=type=local,src={CACHE_ROOT}/rust-source")
        base = "bun" if stage in {"mocks", "web"} else "rust"
        build.append(f"--cache-to=type=local,dest={destination},mode=max")
        build.extend(["e2e/server"] if stage == "mocks" else ["--target", stage, "."])
        tasks.append(
            {
                "key": f"image-{stage}",
                "use": "image-rust-source" if uses_deps else "selection",
                "filter": inputs,
                "docker": True,
                "env": {"BUILD_BASE_DIGEST": "${{ tasks.image-bases.values." + base + " }}"},
                "runner": {"cpus": 4, "memory": "16gb"},
                "timeout": "30m",
                "outputs": {"filesystem": {"filter": {"workspace": [], "system": [destination]}}},
                "run": "\n".join(
                    [
                        *BUILDX,
                        f'sudo install -d -o "$(id -u)" {destination}',
                        shlex.join(build),
                        f"test -s {destination}/index.json",
                    ]
                ),
            }
        )
    return tasks


def sandbox_task(suite: str) -> dict[str, object]:
    """Assemble the current Compose targets and give the sandbox only this run's tags."""
    stages = stages_for(suite)
    uses = ["e2e-dependencies", "captain", "image-cli", *(f"image-{stage}" for stage in stages)]
    if sandbox_args(suite)[0] == "printers":
        uses.append("printers-web")
    caches = shlex.join([f"--set=*.cache-from+=type=local,src={CACHE_ROOT}/{name}" for name in stages])
    receipt = []
    if suite.startswith("composed-"):
        receipt = ["sha=$(git rev-parse HEAD)", f'printf "%s" "{suite}:$sha" > "$RWX_VALUES/receipt"']
    return {
        "key": suite,
        "use": uses,
        "docker": True,
        "cache": False,
        "outputs": {"filesystem": False},
        "runner": {"cpus": 4, "memory": "16gb"},
        "timeout": "60m",
        "run": "\n".join(
            [
                # Keep Buildx's writable config out of the cached plugin directory.
                'export DOCKER_CONFIG="$HOME/.docker-assembly-$RWX_TASK_ID"',
                'mkdir "$DOCKER_CONFIG"',
                f'ln -s {CACHE_ROOT}/cli/cli-plugins "$DOCKER_CONFIG/cli-plugins"',
                *BUILDX,
                f'export {COMPOSED_IMAGE_PROJECT}="prism3d-e2e-images-$RWX_TASK_ID"',
                f"python3 -B -m tools.e2e.hosted bake {suite} | docker buildx bake --file - --load {caches} default",
                f"python3 -B -m tools.ci.rwx_results Playwright {suite} python3 -B -m tools.e2e.hosted test {suite}",
                *receipt,
            ]
        ),
    }


def composed_receipts() -> dict[str, object]:
    """Require both fresh results on the selection checkout, independent of the emitted cells."""
    env = {}
    commands = ["set -eu", "sha=$(git rev-parse HEAD)"]
    for engine in COMPOSED_BACKENDS:
        suite = f"composed-{engine}"
        key = engine.upper()
        env[key] = "${{ tasks." + suite + ".values.receipt }}"
        commands.append(f'test "${key}" = "{suite}:$sha" || {{ echo "Invalid {suite} receipt for $sha"; exit 1; }}')
    return {
        "key": "workshop-receipts",
        "use": "selection",
        "cache": False,
        "env": env,
        "run": "\n".join(commands),
        "outputs": {"filesystem": False},
    }
