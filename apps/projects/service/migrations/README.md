# Projects migrations

Bundled and standalone Projects use the same SQLx migration history for their
selected engine in a dedicated Projects database. Do not point Projects at
another owner's database. Startup must apply pending migrations before
listening and fail if a migration fails.

| Version | PostgreSQL | SQLite |
| --- | --- | --- |
| `0001` Projects baseline | [SQL](postgres/0001_projects.sql) | [SQL](sqlite/0001_projects.sql) |
| `0002` Managed object and destination references | [SQL](postgres/0002_managed_library_objects.sql) | [SQL](sqlite/0002_managed_library_objects.sql) |
| `0003` Whole-project tier approvals and move receipts | [SQL](postgres/0003_project_tiering.sql) | [SQL](sqlite/0003_project_tiering.sql) |

The moved PostgreSQL files retain their bytes, checksums and
`public._sqlx_migrations` history. The SQLite history starts with an empty
database file; it is not an import from PostgreSQL or an upgrade of a
pre-Milestone 1 database. `0001` initializes the Projects storage settings
and, on SQLite, the Discover check-attempt counter. `0002` adds the local
references and journals for managed storage. On a fresh release start, Projects
records the installed Storage catalog's identity and selects its enrolled
default root. `0003` starts with no approved moves. Each `project_tier_moves`
row binds a writer's selection to a Storage assignment revision. Its
`project_tier_inputs` protect resumable copies until switch, replacement or
withdrawal. Migrations do not read, move or write file bytes.

SQLite connections must enable foreign keys and register the `projects_fold`
collation used by the case-insensitive location, model and snapshot name
indexes. SQLite UUIDs are 16-byte BLOBs, booleans are `0` or `1`, and JSON
values, including Discover engines and artifact retention reasons, are text.
Store times as UTC text in `YYYY-MM-DDTHH:MM:SS.ffffffZ` format so indexed time
ordering and retention comparisons agree. Foreign keys remain immediate.
SQLite checks design slot uniqueness immediately: reorder through disjoint
temporary positions within the same write transaction.

Profile and workflow IDs are opaque to Projects. All foreign keys resolve within
the Projects database. The database stores project organization, immutable
revision and artifact metadata, import receipts, snapshots, storage bindings
and retention references. File bytes and working directories stay at their
storage destinations. Back up the database, its matching Storage catalog, and
the files, including working directories that can contain unsaved edits. Use a
consistent SQLite backup that includes committed WAL changes. Keep deployment
and encryption keys separate from database backups.

Add a numbered migration to both histories instead of editing an applied file.
When adding or removing a relation, update the owner check in
[`database.rs`](../src/database.rs) with it. The check runs before migrations,
so allow names used by both clean and supported previously migrated databases.
See [ADR 0007](../../../../docs/adr/0007-schema-migrations.md).
