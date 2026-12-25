# Composed Workshop browser checks

Run the two required Workshop checks from the repository root with Docker Compose, Bun and Python:

```sh
python3 -m tools.e2e.sandbox composed
python3 -m tools.e2e.sandbox composed-postgres
```

Each command runs one Playwright invocation against three disposable Compose projects:
the full `workshop` (`composed.browser.ts`), `without-projects` and `without-workflow`
(both `reduced-release.ts`). They share the full release's image tags only after the runner
matches the Compose build definitions. Ports, keys, networks and database volumes are private
to each project. Teardown covers all three, including a partially started project.

The full release checks installed apps and navigation after one returning sign-in, the live
Printers/Filament spool handoff, the Host-to-Filament dryer binding and Discover opening
the Projects contribution in Settings.
The sandbox supplies an identity issuer, a printer and Home Assistant on its own network,
not replacements for any Prism3D owner.

The access scenarios enroll a Member through a real Host invite with a virtual passkey
in a separate browser context. They compare the Admin and Member controls, reload a saved
Printers fleet preference and a Projects Discover community, and check the owning APIs for
profile isolation. A Member cannot change workshop sign-in policy or administer Storage.

The spool scenario restarts `prism3d` (Host, Machines and Filament), reconnects the private
protocol fixtures and signs in from a fresh browser context. It requires the original printer
ID, slot assignment, spool link and updated weight. The Discover scenario restarts `projects`
and reopens the Member's saved community through Library and Settings. Each restart checks
the process start time and health; databases and volumes stay in place. A random per-run
session key keeps the other scenarios' sessions valid without reaching the test process.

The full Workshop opts into the [read-only Production queue](../docs/development/production-queue.md).
Its page is still a placeholder. The tests call `/api/production/queue` through the package
proxy, checking the fresh empty queue as Admin and Member, refusal before sign-in and after
suspension, and rejection of an Admin write. Seeded queue entries and the internal preparation
journal belong to the service integration suites, not this browser fixture.

Both reduced releases verify the installed manifest, imports, navigation, native stores and
absence of the Production page and queue. `without-projects` also omits Library, Workspace
and Storage. `without-workflow` keeps Projects. To run just one reduced release locally on
SQLite use `python3 -m tools.e2e.sandbox without-projects` or
`python3 -m tools.e2e.sandbox without-workflow`.

To run the same scenarios with a mixed configuration (local only):

```sh
python3 -m tools.e2e.sandbox composed-mixed
```

`composed` adds the browser fixture to the SQLite-first `compose.yaml` with no
PostgreSQL service or URL. `composed-postgres` inserts the shipped
`deploy/compose/postgres.yaml` overlay before the same fixture. Every owner has
its own PostgreSQL database, including Storage. `composed-mixed` uses
`e2e/mixed-postgres.yaml` to opt in only the Storage registry; the Projects
database and the other owners still use SQLite, and Library bytes stay local.
During sign-in setup, read-only probes check migrated Host, Machines, Filament, Production,
Projects and Storage tables in the intended native stores. The SQLite run also checks that
no PostgreSQL service or database URL is present. The PostgreSQL run checks that neither
application created fallback SQLite files in its data directory.
The [package persistence check](../docs/development/ci.md#package-checks)
verifies the engines, migrations, and restart independently of Playwright.

Use `sh e2e/run.sh` for the full local suite and the existing commands for
[standalone, ingress and package recovery](../docs/development/ci.md#temporary-local-only-e2e).
The composed suite does not replace those checks.

## Hosted build and run

On GitHub Actions, the [image jobs](../docs/development/ci.md#e2e-build-cache) resolve Compose
and run Bake before the sandbox starts. Both combined jobs download the same Workshop and Projects
archives by ID from that run. Workshop includes the schema and mocks. The Projects image is
shared with standalone Projects when selected, but its standalone identity fixture is not
needed here. A combined-only run does not build standalone Filament.

The consumer verifies the downloads and resolves the tested checkout's Compose targets again.
It sets `PRISM3D_E2E_COMPOSED_IMAGE_PROJECT` for the restored tags and runs
`python3 -m tools.e2e.hosted test composed-sqlite` or `python3 -m tools.e2e.hosted test composed-postgres`.
The sandbox starts with `--no-build`
and removes its own containers, tags and volumes on exit. Leave that variable unset for the
local commands above. When comparing timings, include archive upload, download and load,
not just Bake and Playwright.

The required [RWX image builds](../docs/development/ci.md#rwx-image-builds) provide local BuildKit
caches rather than the Actions cache. Both providers run the same sandbox against fresh state.

The two jobs run in parallel with separate projects and databases. `composed-sqlite` maps to
the local `composed` sandbox. RWX's `workshop-receipts` task requires a result for each
engine on the tested merge. Actions verifies the two `ci-result-*` artifacts independently.
Neither a mixed run nor a previous commit's receipt can replace a missing engine.
