# Filament service migrations

The filament service applies these files and records them in `_filament_migrations`, not in `prism3d`'s `_sqlx_migrations` (ADR 0015). Name each file `NNNN_description.sql`, as `prism3d` does. A shipped file is never edited (ADR 0007).

The places, spools, drying-entry and drying-entry-spool tables that `crates/prism3d/migrations/0001_workshop.sql` created belong to this service. Change them here. The foreign keys from `printers` and `job_events` to them stay. A new link to a `prism3d` table is an id column without a foreign key.
