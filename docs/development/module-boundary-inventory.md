# Data owner boundaries

The [#535 inventory before the PostgreSQL split](https://github.com/burdick-dev/prism3d/blob/36de4dc8153e76a0f0012b96366a0bad2d4294ce/docs/development/module-boundary-inventory.md)
records the shared-schema callers and the contracts intended to replace them.
The fresh layout below does not import those tables.

| Owner | Shipped database boundary |
| --- | --- |
| [Host](../../host/service/migrations/0001_host.sql) | Profiles, grants, sign-in and shared configuration. The release gives Machines an explicit [grant hold](../../apps/printers/service/src/permissions.rs), not a Host connection. Host AI and Machines' personal Prusa accounts check their settings key in their own databases. |
| [Machines](../../apps/printers/service/migrations/0001_machines.sql) | Equipment sessions, physical job facts, recording policy, cameras, timelapses and machine-side settings. The [physical print feed](module-contracts.md#machines-recorded-prints-v1) publishes qualifications only. No former Production tables or observed-print matcher. |
| [Filament](../../apps/filament/service/migrations/postgres/0001_filament.sql) | Stock, places, label codes, dryer inputs and resulting drying history. The same baseline is used in the bundle, standalone and Supervisor ingress. Installations without Machines start no Machines subscribers; see the [material and usage boundary](machines-filament-cutover.md). |
| [Projects](../../apps/projects/service/migrations/0001_projects.sql) | Files, revisions, membership, Discover, My Designs and hold records. Host profile IDs and execution references are external IDs, not foreign keys to peer stores. The private compatibility socket still belongs to Projects. |
| [Production](../../apps/production/service/migrations/0001_queue.sql) | Inactive opt-in queue and preparation scaffolding. The packaged [queue read](production-queue.md) consults Host access, does not use legacy placement or dispatch records, and accepts no writes. |

The packages do not yet register the separate Observations or Storage owners.
Sampled printer measurements stay in Machines and the climate projection stays
in Filament. Projects' current bytes and storage settings are unchanged.
Settings does not own a database.

## Postgres notifications

`printer_changes` and `filament_changes` still drive their owners' browser
streams. They are not module-to-module delivery. The bundle uses scoped
in-process wakes and recovers through owner-local [replay and projection
contracts](machines-filament-cutover.md). Changes to same-owner notification
transport remain [#540](https://github.com/burdick-dev/prism3d/issues/540).

## Home Assistant

The [source boundary](host-configuration-v1.md#home-assistant-forward-source-and-reverse-binding-checks)
uses a Host fence and separate read-only presence checks for installed binding
owners. A binding cannot commit against a removed source, and a source
replacement cannot bypass an unavailable owner. Power control independently
checks its authority, current binding and provider evidence. Reading a dryer
input cannot authorize a switch command.
