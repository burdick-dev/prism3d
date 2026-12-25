# Filament service migrations

Bundled, standalone, and Supervisor ingress use the same Filament owner
startup and migration rules. `PRISM3D_FILAMENT_DATABASE_URL` selects PostgreSQL
when set to a URL. Without it, Filament opens `filament.sqlite3` in its working
directory; set `PRISM3D_FILAMENT_SQLITE_PATH` to use another file. A failure to
open or migrate the selected backend stops startup instead of trying the other.
An empty URL is invalid. To omit Filament from the Workshop, set
`FILAMENT_PROFILE=without_filament`. The Workshop then skips the inventory
database entirely.

SQLite uses WAL on a local persistent filesystem with one owning process.
New database files are private to the process user on Unix; keep an existing
file and its WAL sidecars in a private data directory as well.
SQLx records only Filament's migrations in that database's `_sqlx_migrations`.
The [Host owner](../../../../host/service/migrations/README.md) independently
selects the database for sign-in, personal AI settings and Home Assistant
source configuration. The read-only catalog is a separate database and does
not determine the owner engine.

The baseline creates inventory, places, labels and tags, integration clients,
the drying detector and its history, and Filament's Machines projections and
usage ledger. Machine, job and Home Assistant source IDs are references to
records held by other owners, not foreign keys. The place sensor projection
keeps only measurements for the bindings Filament owns. It has no Host
credential or source table.

The [PostgreSQL](postgres/0001_filament.sql) and [SQLite](sqlite/0001_filament.sql)
histories use the same migration versions. The PostgreSQL baseline keeps its
original bytes and checksum. The new SQLite baseline requires an empty file,
not a prior database or an import from PostgreSQL. Add a numbered migration in
both histories rather than editing an applied migration. See
[ADR 0007](../../../../docs/adr/0007-schema-migrations.md).

Version 2 replaces the [PostgreSQL trigger helper](postgres/0002_pending_notices.sql)
without changing which records cause invalidations. [SQLite](sqlite/0002_pending_notices.sql)
already has the pending table. On both engines only the Filament process drains
`filament_notices`. These rows are temporary browser and WebSocket hints, not
inventory history. Startup discards them before accepting subscribers.

Back up inventory independently of the Host. Keep pending samples, detector
state and drying history together when backing up or restoring the Filament
database. Never delete migration history to force a downgrade.
