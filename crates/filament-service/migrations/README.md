# Filament service migrations

The filament service applies these files and records them in `_filament_migrations`, not in `prism3d`'s `_sqlx_migrations` (ADR 0015). Name each file `NNNN_description.sql`, as `prism3d` does. A shipped file is never edited (ADR 0007).

This service owns places, spools, drying entries and their links. The mounted
workshop runs `migrate` against `PRISM3D_FILAMENT_DATABASE_URL`, never against
the workshop database. Filament and Machines refer to each other's records by
opaque UUID, not foreign key.

All products start with the owner-local SQL from
`standalone/0000_filament_tables.sql`; the bundle and Supervisor append their own
bootstrap statements in that transaction. The bundle's extra statement is an
empty compatibility view for legacy detector migrations, not a source of Host
state. `bundled/0043` drops it. The SQLx checksums are product-specific. Former
shared-workshop SQL `0012` and `0032` is retained in
[`migration-history/`](../migration-history/) and is not executed by the bundle.
Standalone databases that already applied `0032` keep its checksum. All paths
use an owner-local `filament_places` view. #539 owns the generalized baseline
and single migration path.

Each standalone host requires its own initially empty database. Do not switch between them:

- Local sign-in (`migrate_standalone`) uses the original `0000`. `standalone/0033_local_identity.sql` adds local sign-in storage without importing any accounts, grants or credentials. Its contract matches the identity parts of workshop migrations `0003`, `0006`, `0029`–`0031` and `0045`, not fleet preferences or printer tables.
- The Home Assistant App (`migrate_home_assistant`) appends `home-assistant/profiles.sql.inc` to `0000` in the same SQLx transaction. The App stores only the verified Home Assistant user ID as `profiles.id` (`uuid`), not a local ID or grants. Its distinct `0000` checksum prevents switching hosts even if startup stopped after the baseline or a local installation predates `0033`. The App never runs `0033`, so the local permissions and recovery commands also reject its history.

Both standalone hosts run `standalone/0034_local_ai.sql` after their respective `profiles` tables exist (ADR 0027). It matches the final schema of workshop migrations `0037`, `0038` and `0040`–`0043`. It does not import providers, model choices, sign-ins or keys. The bundle runs neither `0033` nor `0034`; Prism3D owns those records there.

All hosts run `0035_place_sensors.sql`. Existing bindings keep their revisions. Each device at a place has one row, and each role at that place has one device. Updating or removing a binding discards only that revision's observations. Publishers must check the current source and lock the matching binding revision through publication.

The bundle holds the exact Host source through an in-process port and retains
only Filament's binding and scoped observations locally. For the local sign-in
release, `standalone/0036_home_assistant.sql` initializes the configuration
with no connection. The App runs `home-assistant/0037_app_source.sql` instead:
its `home_assistant_connection` table seeds the installation ID and revision
once, fixes `url` to `supervisor`, and has no credential column.

`0038_automatic_drying.sql` applies to all three hosts. It leaves detection off and existing manual and AMS entries unchanged. Only configured dryers capture power observations and spool visits. Keep the detector, pending samples and history together when backing up and restoring.

`0039_assisted_drying.sql` adds optional targets to the shared session record. Runs without targets remain automatic. Active plans, visits and temperature observations survive restart; finishing projects the visits to inventory history and keeps only the measured peak.

`0040_tailnet_read_failure_code.sql` adds a stable reason to failed tailnet reads. It leaves existing explanations intact; the code is null until the next failed read and both fields clear on success.

`0041` installs the owner-local material projections, attribution ledger and
checkpoints. `0042` installs the owner-local view. `0043` splits the detector's
source dependency in the bundle. SQLx sorts each set by version. Keep numbers
unique across all folders. The `.sql.inc` files are part of `0000`, not
separately numbered migrations. Never edit any baseline bytes or the separator
after shipping. The App explicitly selects `0034` from the local migrations.
Run `python3 -m tools.ci.migration_numbers` and test all three paths with
`cargo test --locked -p filament-service --test application migrations::`.

Back up Postgres before upgrading. An older Filament binary that does not
recognize the current migration history will refuse to start. To keep
subsequent inventory changes, recover forward with a compatible build. If you
must return to the old binary, restore its matching pre-upgrade backup; that
snapshot excludes later writes. Never delete migration history to force a
downgrade or restore a shared-workshop dump as either owner.
