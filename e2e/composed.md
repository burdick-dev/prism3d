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
  -f compose.yaml -f e2e/compose.yaml build --print > "$RUNNER_TEMP/composed.json"
```

Set `PRISM3D_E2E_COMPOSED_IMAGE_PROJECT` as job-level `env` so it also reaches the run step.
Use the existing pinned `docker/bake-action` with `source: .`,
`files: ${{ runner.temp }}/composed.json`, `targets: default`, `load: true`, and
`set: "*.cache-from=type=gha,scope=e2e-rust"`. Do not restore previously published images.
The `main`-only `rust-cache` job writes the cache; pull requests only import layers
and build from source on a miss. `prism3d` and
`workshop-schema` share the same binary build target. The other build targets are
`projects` and the protocol mocks; this lane does not build standalone Filament.

After Bake, run `python3 -m tools.e2e.sandbox composed`. The runner gives the exact-candidate
images its own tags, starts on its own ports with `--no-build`, and removes its own containers,
tags and volumes on exit. The build tags belong to the disposable hosted runner. Without
the build project environment variable, the runner builds directly from the checkout.
Record build (including cache transfer), setup, Playwright and teardown times separately;
selecting fewer tests does not remove the image build cost on a cold runner.

## Database coverage

The browser sandbox runs Machines and Projects on SQLite and leaves Host, Filament,
and Production on PostgreSQL. The migration command and the Workshop share the
disposable Machines file. Projects also uses a separate, writable SQLite
catalog for managed Storage, and Filament ships a read-only SQLite reference catalog.
There is no packaged SQLite-only deployment to select today. This is one run of the
current packaging, not the automatic two-deployment parity required by
[#536](https://github.com/burdick-dev/prism3d/issues/536) after
[#544](https://github.com/burdick-dev/prism3d/issues/544).
