# Data owner boundaries

The [#535 inventory before the PostgreSQL split](https://github.com/burdick-dev/prism3d/blob/36de4dc8153e76a0f0012b96366a0bad2d4294ce/docs/development/module-boundary-inventory.md)
records the shared-schema callers and the contracts intended to replace them.
The fresh layout below does not import those tables.

| Owner | Shipped database boundary |
| --- | --- |
| [Host](../../host/service/migrations/README.md) | Profiles, grants, sign-in and shared configuration. The release gives Machines an explicit [grant hold](../../apps/printers/service/src/permissions.rs), not a Host connection. Host AI and Machines' personal Prusa accounts check their settings key in their own databases. |
| [Machines](../../apps/printers/service/migrations/) | Equipment sessions, physical job facts, recording policy, cameras, timelapses and machine-side settings. The [physical print feed](module-contracts.md#machines-recorded-prints-v1) publishes qualifications only. No former Production tables or observed-print matcher. |
| [Filament](../../apps/filament/service/migrations/postgres/0001_filament.sql) | Stock, places, label codes, dryer inputs and resulting drying history. The same baseline is used in the bundle, standalone and Supervisor ingress. Installations without Machines start no Machines subscribers; see the [material and usage boundary](machines-filament-cutover.md). |
| [Projects](../../apps/projects/service/migrations/README.md) | Files, revisions, membership, Discover, My Designs and hold records. Host profile IDs and execution references are external IDs, not foreign keys to peer stores. The private compatibility socket still belongs to Projects. |
| [Production](../../apps/production/service/migrations/) | Inactive opt-in queue and preparation scaffolding. The packaged [queue read](production-queue.md) consults Host access, does not use legacy placement or dispatch records, and accepts no writes. |
| [Storage](../../storage/service/README.md) | Managed locations and objects. Projects uses the [Storage contract](storage-objects-v1.md), not the registry's SQLite file or PostgreSQL database. |

The packages do not yet register Observations. Sampled printer measurements
stay in Machines and the climate projection stays in Filament.
Settings does not own a database.

## Postgres notifications

Only Machines still listens to a PostgreSQL channel. On both engines
the [browser streams](../adr/0020-server-data-and-change-stream.md#the-change-stream)
announce committed changes, never rolled-back writes. An event can cover
several changes. If the relay misses updates, `reset` tells browsers to read
again; it cannot advance a backend reader's checkpoint.

| Owner | Transactional sources | Browser delivery |
| --- | --- | --- |
| [Filament](../../apps/filament/service/src/changes.rs) | Stock and related tags, events and prints; places, dryer settings, sessions, temperatures and drying history; reusable spool types. Besides triggers, [climate binding edits](../../apps/filament/service/src/place_climate/store.rs) name the place and [printer display reconciliation](../../apps/filament/service/src/printer_places/store.rs) can invalidate all places. | On both engines the owner drains `filament_notices` and broadcasts in process. Events carry codes or a whole kind, never the underlying records. The normal API authorizes the subsequent read. |
| [Machines](../../apps/printers/service/src/printers/changes.rs) | Printer and job changes, excluding unchanged updates. Inserting or deleting readings announces `sampled` for the affected printers. | PostgreSQL `printer_changes` or the bounded SQLite `printer_change_outbox`. [Each stream](../../apps/printers/service/src/printers/events.rs) receives the caller's list view, a removed ID or sampled IDs. [Picture changes](../../apps/printers/service/src/printers/pictures.rs) wake the relay from memory, without a database write. |

Neither stream carries commands or module-to-module delivery. The bundle uses
scoped in-process wakes and [owner replay and projection contracts](machines-filament-cutover.md).
For example, [inventory recovery](../../crates/prism3d/src/filament_mount.rs)
checks Filament's revision to invalidate inventory-backed views; Machines
does not read Filament's pending notices.

## Home Assistant

The [source boundary](host-configuration-v1.md#home-assistant-forward-source-and-reverse-binding-checks)
uses a Host fence and separate read-only presence checks for installed binding
owners. A binding cannot commit against a removed source, and a source
replacement cannot bypass an unavailable owner. Power control independently
checks its authority, current binding and provider evidence. Reading a dryer
input cannot authorize a switch command.
