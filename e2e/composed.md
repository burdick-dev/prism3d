# Composed Workshop browser checks

Run from the repository root with Docker Compose, Bun and Python:

```sh
python3 -m tools.e2e.sandbox composed
```

This runs only `composed.browser.ts` against the real packaged Workshop: installed apps and
navigation after one returning sign-in; the live Printers/Filament spool handoff; the
Host-to-Filament dryer binding; and Discover opening the Projects contribution in Settings.
The sandbox supplies an identity issuer, a printer and Home Assistant on its own network,
not replacements for any Prism3D owner. Production is checked as a destination only.

To run the same scenarios with the opt-in database configurations:

```sh
python3 -m tools.e2e.sandbox composed-postgres
python3 -m tools.e2e.sandbox composed-mixed
```

`composed` adds the browser fixture to the SQLite-first `compose.yaml` with no
PostgreSQL service or URL. `composed-postgres` inserts the shipped
`deploy/compose/postgres.yaml` overlay before the same fixture. Every owner has
its own PostgreSQL database, including Storage. `composed-mixed` uses
`e2e/mixed-postgres.yaml` to opt in only the Storage registry; the Projects
database and the other owners still use SQLite, and Library bytes stay local.
The [package persistence check](../docs/development/ci.md#package-checks)
verifies the engines, migrations, and restart independently of Playwright.

Use `sh e2e/run.sh` for the full local suite and the existing commands for
[standalone, ingress and package recovery](../docs/development/ci.md#temporary-local-only-e2e).
The composed suite does not replace those checks or enable hosted E2E on its own.

## Hosted build and run

On a disposable Linux runner with the repository's pinned Bun and Docker Buildx, install
the Chromium system dependencies and print the build plan for the tested checkout:

```sh
bun install --cwd e2e --frozen-lockfile
(cd e2e && bunx playwright install-deps chromium)

export PRISM3D_E2E_COMPOSED_IMAGE_PROJECT="prism3d-e2e-images-$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT-postgres"
docker compose --env-file /dev/null -p "$PRISM3D_E2E_COMPOSED_IMAGE_PROJECT" \
  -f compose.yaml -f deploy/compose/postgres.yaml -f e2e/compose.yaml \
  build --print > "$RUNNER_TEMP/composed.json"
```

Set `PRISM3D_E2E_COMPOSED_IMAGE_PROJECT` as job-level `env` so it also reaches the run step.
Use the existing pinned `docker/bake-action` with `source: .`,
`files: ${{ runner.temp }}/composed.json`, `targets: default`, `load: true`, and
`set: "*.cache-from=type=gha,scope=e2e-rust"`. Do not restore previously published images.
The `main`-only `rust-cache` job writes the cache; pull requests only import layers
and build from source on a miss. `prism3d` and
`workshop-schema` share the same binary build target. The other build targets are
`projects` and the protocol mocks; this lane does not build standalone Filament.

After Bake, run `python3 -m tools.e2e.sandbox composed-postgres`. The runner gives the exact-candidate
images its own tags, starts on its own ports with `--no-build`, and removes its own containers,
tags and volumes on exit. The build tags belong to the disposable hosted runner. Without
the build project environment variable, the runner builds directly from the checkout.
Record build (including cache transfer), setup, Playwright and teardown times separately;
selecting fewer tests does not remove the image build cost on a cold runner.

The required [RWX image builds](../docs/development/ci.md#rwx-image-builds) provide local BuildKit
caches rather than the Actions cache. Both providers run the same sandbox against fresh state.

The hosted check still selects just one lane. [#536](https://github.com/burdick-dev/prism3d/issues/536)
owns running both `composed` (SQLite) and `composed-postgres` automatically,
with separate receipts, artifacts and engine assertions for the same scenarios.
