# Filament service migrations

All releases run `filament_service::migrate` against the database configured
by `PRISM3D_FILAMENT_DATABASE_URL`. SQLx records only Filament's migrations in
that database's `_sqlx_migrations`. The Host uses `DATABASE_URL` and migrates
sign-in, personal AI settings and Home Assistant source configuration separately.

The baseline creates inventory, places, labels and tags, integration clients,
the drying detector and its history, and Filament's Machines projections and
usage ledger. Machine, job and Home Assistant source IDs are references to
records held by other owners, not foreign keys. The place sensor projection
keeps only measurements for the bindings Filament owns. It has no Host
credential or source table.

This is a fresh baseline, not an upgrade path from a pre-split installation.
Start with an empty database. After the baseline has shipped, add numbered
migrations instead of editing applied ones. See [ADR 0007](../../../docs/adr/0007-schema-migrations.md).

Back up inventory independently of the Host. Keep pending samples, detector
state and drying history together when backing up or restoring the Filament
database. Never delete migration history to force a downgrade.
