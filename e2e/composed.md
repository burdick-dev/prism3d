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

On GitHub Actions, the [image jobs](../docs/development/ci.md#e2e-build-cache) resolve Compose
and run Bake before the sandbox starts. The combined job downloads the Workshop and Projects
archives by ID from that run. Workshop includes the schema and mocks. The Projects image is
shared with standalone Projects when selected, but its standalone identity fixture is not
needed here. A combined-only run does not build standalone Filament.

The consumer verifies the downloads and resolves the tested checkout's Compose targets again.
It sets `PRISM3D_E2E_COMPOSED_IMAGE_PROJECT` for the restored tags and runs
`python3 -m tools.e2e.hosted test composed-postgres`. The sandbox starts with `--no-build`
and removes its own containers, tags and volumes on exit. Leave that variable unset for the
local commands above. When comparing timings, include archive upload, download and load,
not just Bake and Playwright.

The advisory [RWX image builds](../docs/development/ci.md#rwx-image-builds) provide local BuildKit
caches rather than the Actions cache. Both providers run the same sandbox against fresh state.

The hosted check still selects just one lane. [#536](https://github.com/burdick-dev/prism3d/issues/536)
owns running both `composed` (SQLite) and `composed-postgres` automatically,
with separate receipts, artifacts and engine assertions for the same scenarios.
