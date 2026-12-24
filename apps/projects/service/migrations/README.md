# Projects migrations

Bundled and standalone Projects apply the same PostgreSQL migrations before they
listen, using SQLx's default `public._sqlx_migrations` history in the dedicated
Projects database. Do not point Projects at another owner's database. The first
migration is a fresh baseline, not an upgrade of a pre-Milestone 1 database.

The baseline was reviewed against the schema produced by applying the previous
Projects migrations to an empty PostgreSQL 17 database. It seeds only the
storage-settings singleton. `0002` adds managed object and destination
references, but does not adopt older Library data. On a fresh release start,
Projects records the installed Storage catalog's identity and selects its
enrolled default root. Migrations do not read, move or write file bytes.

Profile and workflow IDs are opaque to Projects. All foreign keys resolve within
the Projects schema. The database stores project organization, immutable revision
and artifact metadata, import receipts, snapshots, storage bindings and retention
references. File bytes and working directories stay at their storage
destinations. Back up the database, its matching Storage catalog, and the files,
including working directories that can contain unsaved edits. Keep deployment
and encryption keys separate from database backups.

When adding a migration that creates or removes a relation, update the owner
check in [`database.rs`](../src/database.rs) with it. The check runs before
migrations, so allow names used by both clean and supported previously migrated
databases.
