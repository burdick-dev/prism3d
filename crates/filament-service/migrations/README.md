# Filament service migrations

The filament service applies these files and records them in `_filament_migrations`, not in `prism3d`'s `_sqlx_migrations` (ADR 0015). Name each file `NNNN_description.sql`, as `prism3d` does. A shipped file is never edited (ADR 0007).

The places, spools, drying-entry and drying-entry-spool tables that `crates/prism3d/migrations/0001_workshop.sql` created belong to this service. Change them here. The foreign keys from `printers` and `job_events` to them stay. A new link to a `prism3d` table is an id column without a foreign key.

Bundled startup calls `migrate` after `prism3d` creates those tables. For an empty standalone database, `migrate_standalone` starts with `standalone/0000_filament_tables.sql`: just those four original tables and their indexes, not a snapshot of today's schema. Both paths apply new files from this directory. Only the bundle runs `0012_ams_place_serial.sql`, a one-time repair of old AMS records that updates `printers`.

SQLx checks the same `_filament_migrations` table against the selected path. Version `0000` is unknown to the bundle and `0012` is unknown to standalone, so switching paths fails rather than rewriting history. Migration `0032` uses that baseline marker to define the `filament_places` view: standalone reads stored place names; bundled reads current printer names for external holders. A missing workshop table is not a signal to change mode.

`standalone/0033_local_identity.sql` adds local sign-in storage without importing any accounts, grants or credentials. Its contract matches the identity parts of workshop migrations `0003`, `0006`, `0029`–`0031` and `0045`, not fleet preferences or printer tables.

`standalone/0034_local_ai.sql` creates the empty AI tables for those local profiles (ADR 0027). It matches the final schema of workshop migrations `0037`, `0038` and `0040`–`0043`. It does not import providers, model choices, sign-ins or keys. The bundle runs neither standalone migration; Prism3D owns those records there.

SQLx sorts the combined standalone and shared migrations by version. Keep numbers unique across both folders: the next migration in either folder is `0035`. Run `python3 scripts/check_migration_numbers.py` from the repository root and test changes to identity and AI storage against both hosts with `cargo test -p filament-service --test application migrations::`.

Back up Postgres before upgrading. Once `0034` commits, an older standalone binary that does not recognize it will refuse to start, even if AI is not configured. To keep subsequent inventory changes, recover forward with a compatible build. If you must return to the old binary, restore its matching pre-upgrade backup; that snapshot excludes later writes. Never delete migration history to force a downgrade.
