# Filament service migrations

The filament service applies these files and records them in `_filament_migrations`, not in `prism3d`'s `_sqlx_migrations` (ADR 0015). Name each file `NNNN_description.sql`, as `prism3d` does. A shipped file is never edited (ADR 0007).

The places, spools, drying-entry and drying-entry-spool tables that `crates/prism3d/migrations/0001_workshop.sql` created belong to this service. Change them here. The foreign keys from `printers` and `job_events` to them stay. A new link to a `prism3d` table is an id column without a foreign key.

Bundled startup calls `migrate` after `prism3d` creates those tables. Both standalone hosts start with `standalone/0000_filament_tables.sql`: just those four original tables and their indexes, not a snapshot of today's schema. All hosts apply new files from this directory. Only the bundle runs `0012_ams_place_serial.sql`, a one-time repair of old AMS records that updates `printers`.

SQLx checks the same `_filament_migrations` table against the selected path. Version `0000` is unknown to the bundle and `0012` is unknown to standalone, so switching paths fails rather than rewriting history. Migration `0032` uses that baseline marker to define the `filament_places` view: standalone reads stored place names; bundled reads current printer names for external holders. A missing workshop table is not a signal to change mode.

Each standalone host requires its own initially empty database. Do not switch between them:

- Local sign-in (`migrate_standalone`) uses the original `0000`. `standalone/0033_local_identity.sql` adds local sign-in storage without importing any accounts, grants or credentials. Its contract matches the identity parts of workshop migrations `0003`, `0006`, `0029`–`0031` and `0045`, not fleet preferences or printer tables.
- The Home Assistant App (`migrate_home_assistant`) appends `home-assistant/profiles.sql.inc` to `0000` in the same SQLx transaction. The App stores only the verified Home Assistant user ID as `profiles.id` (`uuid`), not a local ID or grants. Its distinct `0000` checksum prevents switching hosts even if startup stopped after the baseline or a local installation predates `0033`. The App never runs `0033`, so the local permissions and recovery commands also reject its history.

Both standalone hosts run `standalone/0034_local_ai.sql` after their respective `profiles` tables exist (ADR 0027). It matches the final schema of workshop migrations `0037`, `0038` and `0040`–`0043`. It does not import providers, model choices, sign-ins or keys. The bundle runs neither `0033` nor `0034`; Prism3D owns those records there.

All hosts run `0035_place_sensors.sql`. Existing bindings keep their revisions. Each device at a place has one row, and each role at that place has one device. Updating or removing a binding discards only that revision's observations. Publishers must check the current source and lock the matching binding revision through publication.

The `home_assistant_source` view publishes only `url` and `source_id`. In the bundle Prism3D owns it. Local sign-in runs `standalone/0036_home_assistant.sql`, matching workshop migrations `0021` and `0023` with no connection configured. The App runs `home-assistant/0037_app_source.sql` instead: its `home_assistant_connection` table seeds the installation ID and revision once, fixes `url` to `supervisor` and has no credential column.

`0038_automatic_drying.sql` applies to all three hosts. It leaves detection off and existing manual and AMS entries unchanged. Only configured dryers capture power observations and spool visits. Keep the detector, pending samples and history together when backing up and restoring.

`0039_assisted_drying.sql` adds optional targets to the shared session record. Runs without targets remain automatic. Active plans, visits and temperature observations survive restart; finishing projects the visits to inventory history and keeps only the measured peak.

`0040_tailnet_read_failure_code.sql` adds a stable reason to failed tailnet reads. It leaves existing explanations intact; the code is null until the next failed read and both fields clear on success.

SQLx sorts each set by version. Keep numbers unique across all folders: the next migration is `0041`. The `.sql.inc` file is part of `0000`, not a separately numbered migration. Never edit either part of the App baseline or the separator between them after shipping. The App explicitly selects `0034` from the local migrations; include future shared AI changes in both sets. Run `python3 -m tools.ci.migration_numbers` from the repository root and test all hosts with `cargo test -p filament-service --test application migrations::`.

Back up Postgres before upgrading. Once `0040` commits, an older Filament binary that does not recognize it will refuse to start, even if Tailscale is not configured. To keep subsequent inventory changes, recover forward with a compatible build. If you must return to the old binary, restore its matching pre-upgrade backup; that snapshot excludes later writes. Never delete migration history to force a downgrade.
