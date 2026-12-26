# Data-owner queries

[ADR 0007](../adr/0007-schema-migrations.md#query-library) selects SeaQuery 1.0
and `sea-query-sqlx` 0.9 over SQLx 0.9. Keep the statement definition in the
owning store. Use static identifiers and bind values through `build_sqlx`;
`AssertSqlSafe` at the SQLx call asserts that the SQL came from the builder,
not from an interpolated value. Keep the existing SQLx row mapping and
executor: a query that used the caller's transaction must not issue a new pool
request. Do not select another owner's tables to make a query portable.

The #546 conversion runs existing PostgreSQL migrations and queries on
disposable PostgreSQL. It neither starts a SQLite owner nor changes a migration.
Storage's SQLite and PostgreSQL registry shares a builder. Snapshot pin
selection uses one transaction: the SQLite writer or PostgreSQL `FOR SHARE`
on the publication and its backing orders the inventory against release and
tier switches. Both local cleanup paths exclude pinned physical IDs.
The [Observations store](../../observations/service/src/store.rs) uses the
same builders for both engines. The lineage check and each read use one
snapshot, including scoped replay counts and page rows. PostgreSQL uses
read-only repeatable read for this and `FOR SHARE` on the owner row through
each mutation. SQLite inspects its schema before enabling WAL and reserves
the writer with `BEGIN IMMEDIATE` before checking lineage for a mutation.
PostgreSQL sets a transaction-local five-second statement timeout on writes
so a blocked source or lineage lock cannot indefinitely hold a dryer assignment.
Single-series and paired dryer replay use the same receipt and interval checks.
Use the owning tests to prove the result, not a snapshot of emitted SQL. For
example, Filament's inventory suite checks fractional weights in `RETURNING`,
catalog JSON and rollback when a history insert fails. Its owner-boundary suite
checks replay and checkpoint upserts, including a page that rolls back without
advancing the checkpoint. The Host source-configuration suite checks that a
hold waits for a conflicting writer and rechecks the source revision.

### Engine-specific operations

An ordinary join, projection, parameterized write or upsert stays in the
builder. Name the operations that require a backend's semantics; don't widen
the transaction gap or drop a predicate to fit the portable API.

| Store operation | PostgreSQL behavior to preserve |
| --- | --- |
| Shared `prism3d_snapshots::store` | Each owner verifies its schema and selects committed references inside the same read-only repeatable-read transaction as its PostgreSQL export. `json_build_array` preserves PostgreSQL's row conversion, including arrays and binary fields. A release fence protects sequence allocations. SQLite inventories the completed online backup, not another live read. |
| Filament `details::store::lock_refresh` | The transaction-scoped advisory lock serializes catalog refresh across simultaneous starts. |
| Filament `details::store::save_copies` | A typed JSON recordset and a data-modifying CTE write one batch and derive its history from only the returned updated rows, in spool order. |
| Filament `details::store::outdated_copies` | JSON text extraction distinguishes a missing copy from a present copy whose catalog version is null. |
| Filament `displace::store::lock` | The place-key advisory lock serializes assignments even when a position has no occupant to lock. |
| Filament `displace::store::move_occupants_to_holding` | A data-modifying CTE records history from precisely the displaced spools in the same statement. |
| Filament `database::read_snapshot` | `SET TRANSACTION` gives the related stock, places, drying, and spool reads a consistent read-only snapshot. |
| Filament `linking::store_links` | Expand a typed JSON batch and record history from precisely the updated rows. |
| Filament `machines::occupancy::store::latest_observations` | `FETCH FIRST … WITH TIES` must retain all observations sharing the latest timestamp so uncertain evidence cannot charge a spool. |
| Filament `machines::occupancy::store::queue_reconciliation` | Extract the machine from usage evidence and cast it to UUID before matching pending records. |
| Filament `network::store::overlap` | Check typed network overlap against the input array in its original order using `WITH ORDINALITY`. |
| Filament `place_climate::projection::{set_statement_timeout, upsert_readings}` | Bound the transaction's waits; recheck the exact binding and lock it as the typed JSON batch is written so revocation cannot overtake a dispatched commit. |
| Filament `print_usage::store::lock` | The transaction advisory lock serializes the receiver, corrections, and review against the same usage ledger. |
| Filament `printer_places::store::external_place` | The literal partial-index predicate must remain visible in the `ON CONFLICT` target when PostgreSQL uses a cached generic plan. |
| Filament `printer_places::store::write_slots` | A typed JSON batch drives the snapshot delete and upsert in one statement; a no-op doesn't invalidate the UI. |
| Filament `changes::drain_notices` | A `DELETE … RETURNING` CTE consumes one committed snapshot. Deduplicate the returned notices before limiting the result, not when inserting: a later commit for the same ID must survive the drain. |
| Filament `recent_prints::store::save_summaries` | The PostgreSQL display row type decodes a JSON batch for a single upsert. |
| Filament `spoolman::numbers::{vendors, filaments}` | Preserve first spelling per folded key and correlate results to their exact input positions, including duplicates, using `DISTINCT ON` and `WITH ORDINALITY`. |
| Filament `tailscale::store::upsert_postgres_devices` | One typed JSON recordset upserts the observed devices and their native `inet[]` addresses. |
| Filament `spoolman::addresses::store::followed::remove_postgres_old` | `DELETE USING` consults the current, present device and compares against the networks in its `inet[]`. Keep entries for departed devices. |
| Filament `trusted_proxies::store::trust_serve` | Expand ordered network candidates into one exclusion-aware insert and return only added proxies. |
| Host Identity `bootstrap::freeze_roster`, `profiles::{lock_join_codes, lock_enrollment_roster}` | Table locks serialize nomination, code rotation, and enrollment even when there is no existing record to lock. Preserve their lock order. |
| Host Identity `sign_in::passkey_store::hold_for_use` | One query combines `FOR SHARE` of the profile and `FOR UPDATE` of the passkey; SeaQuery supports one row-lock clause. |
| Host `prism3d_host_db::Transaction::limit_source_wait` | `SET LOCAL statement_timeout` bounds server-side source and credential lock waits without changing the transaction lifetime. |
| Host `source_configuration::store::acquire` | A read-committed transaction with a server-side statement timeout and a `FOR SHARE` lock holds the verified source until its consumer finishes. |
| Projects `database::migrations` | Read each engine's schema catalog to reject a peer database before SQLx runs any migrations; verify SQLite entered WAL mode. |
| Projects `database::transaction::Pool::read` | Set PostgreSQL's read-only repeatable-read isolation level before reading a snapshot. |
| Projects `library::settings::store::{projection::project_batch, try_exclusive}` | Keep the PostgreSQL parallel-array upsert that changes only differing rows, and the non-waiting table lock that fences new aliases during cleanup. SQLite uses the same changed-only rule and checks all relevant location pins under its writer reservation. |
| Projects `library::credit::record` | Construct attribution from saved rows, stripping JSON nulls and retaining artifact slice metadata. |
| Projects `library::files::records::{history_rows, history}` | Preserve ordered JSON history, membership visibility, UTC fields, and the recursive closure of every retained root. |
| Projects `library::snapshots::restore::{copy_snapshot_records, sqlite::maps_sql}` | Materialize the restore ID mappings once, then copy the whole graph atomically. PostgreSQL uses writable CTEs; SQLite uses transaction-local temporary mappings and foreign-key-ordered copies. |
| Projects `library::working::lock_publisher` | The advisory lock serializes publishers without holding the project row locked across storage I/O. |
| Machines `home_assistant::power::store::{limit_wait, lock_outlet}` | Keep the transaction-local timeout and the exact PostgreSQL advisory key used to fence a possibly absent row. |
| Machines `printers::positions::{upsert, detach_missing}` | Zip typed arrays (including null elements and composite slot keys) in one statement; independent array matches have different semantics. |
| Machines `printers::materials::{feed::append, occupancy::stamp, placement::lock_placement}` | Allocate contiguous feed positions atomically, zip complete composite keys, and retain the non-waiting table lock that orders placement and removal. |
| Machines `printers::history::store::keep_postgres` | Zip the sampled values with their nullable targets while checking the locked connection in the same insert. |
| Machines `printers::timelapses::{capture::save_frame, library::store::save}` | Only a frame accepted by the job update may be inserted; keep bulk mode changes paired with their locked printer IDs. |
| Machines `printers::usage::store::append_postgres` | Allocate ordered usage positions with the tail update in one writable CTE. Both engines read replay bounds and changes in one snapshot. |
| Machines `prusa::store::consent::claim` | The locked update claims a verifier once and returns its pre-update value. |
| Production `store::Store::{connect, connect_sqlite}` | Check each engine's schema catalog before migrations; verify SQLite entered WAL mode. |

### Filament on SQLite

The owner seam selects a concrete SQLx pool and uses the matching SeaQuery
builder at execution. Ordinary statements are shared. PostgreSQL keeps its
native locks, timestamp and numeric codecs, and existing migration checksum.
SQLite takes the writer reservation before checking write preconditions and
uses a deferred transaction for read snapshots. A PostgreSQL write CTE can
become ordered reads and writes on that same SQLite transaction, never
independent requests to the pool. Occupancy ties, ordered batches, and the
`places:` notice on actual changes are kept.

SQLite stores UUIDs as BLOBs, UTC times as fixed six-digit fractional text,
and JSON as text. Its exact Machines revision numbers remain decimal text;
inventory weights use the same three-decimal scale at the store boundary.
SQLite's CIDR predicates compare normalized, big-endian inclusive bounds of
one address family, with triggers checking both network lists during writes.
On both engines the [Filament relay](../../apps/filament/service/src/changes.rs)
drains committed invalidations into the in-process feed. SQLite deduplicates
in the pending table and holds its writer reservation across the read and
delete. PostgreSQL allows independent concurrent inserts and drains a single
statement snapshot, without a cursor or a listening connection. More than
1,024 distinct notices, a failed drain and recovery each trigger `reset`.
This feed is not a durable event consumer.

The SQLite owner suites check ordering and round-trip instants, including
records sharing one millisecond. Opening the separate read-only catalog and
applying the reviewed `.sql` migrations are not owner runtime queries.

### Host on SQLite

Host's identity, AI and Home Assistant stores share only the Host owner
executor. PostgreSQL keeps its baseline, row/advisory/table locks, native
arrays and timestamp types. SQLite takes `BEGIN IMMEDIATE` before reading
preconditions for a write or an external operation protected by a Host fence.
An operation holding both a grant and a source/credential must use one Host
transaction, not take the SQLite writer reservation twice. The grant is
checked before the source and the Host fence survives the peer operation.
Read-only lookups use the pool. Admission that checks a credential and its
grant together uses a deferred SQLite snapshot, never a writer reservation or
an authorization to perform a later write. SQLite compares
UUIDs as BLOBs, persists grant scopes and the frozen roster as JSON, and uses
fixed six-digit UTC time text. No Host store reads another owner's tables.

### Projects on SQLite

Projects selects a typed SQLx pool once and renders its shared SeaQuery
statements for that pool or the caller's transaction. SQLite stores UUIDs as
16-byte blobs, JSON as text, and UTC timestamps with six fractional digits.
`projects_fold` compares model, location, and snapshot names without case.
History and copy credit keep structured JSON equality, ordered source
provenance, and canonical UUID spelling. Discover advances its SQLite attempt
counter before calling a provider; My Designs stages moves through disjoint
positions so immediate uniqueness checks cannot reject a valid reorder.

SQLite reserves its writer before checking mutation preconditions. During slow
byte I/O, location pins preserve the same removal and cleanup fences without
blocking unrelated metadata changes. Durable cleanup intents and working path
progress are still committed before or separately from publication. The writer
transaction is reacquired for the final membership, generation, and binding
checks. A local per-project guard serializes working-directory publishers;
PostgreSQL keeps its advisory lock. Managed Storage remains a separate owner
with its own transactions, identity, and database.

### Machines on SQLite

Printers selects one Machines database. Its stores, including the existing
bundled Prusa stores, share one SeaQuery execution boundary. PostgreSQL keeps
its migration checksum, locks and native value types. SQLite uses 16-byte UUIDs,
JSON text, and UTC timestamps with six fractional digits. It takes `BEGIN
IMMEDIATE` before checking write preconditions; related reads use a deferred
snapshot. Use the same writer for guarded batches and read trigger-normalized
state back on that writer when SQLite `RETURNING` would show the earlier row.
Host still owns identity and source grants; acquire those holds before the
Machines writer when a command or edit requires both.

Readings, job history, camera and timelapse metadata stay in Machines.
Machines also owns temporary frames, inline video and the journal for
[managed clips](README.md#managed-clip-transition). It accesses managed bytes
only through the Storage port, never through a query against another owner.
The [fleet relay](../../apps/printers/service/src/printers/changes/journal.rs)
follows the most recent 1,024 committed changes on both engines. Readers do
not delete notices. SQLite's single writer orders them. [PostgreSQL](../../apps/printers/service/migrations/postgres/0002_change_journal.sql)
assigns positions in a deferred trigger: writers can edit different machines
in parallel, then briefly serialize on a transactional counter at commit.
A sequence alone could leave holes on rollback or let a later commit hide an
earlier writer's change. No PostgreSQL listener is required.

The relay sends `reset` on a gap, on journal failure and after it establishes
a fresh baseline. The browser cursor never replaces the durable material,
usage or recorded-print stream positions.

### Production on SQLite

Both engines page requests before aggregating reservations, in one statement.
PostgreSQL keeps its native ordered UUID array; SQLite aggregates ordered UUID
hex as JSON from the same BLOB IDs. The private preparation journal shares the
same conflict-do-nothing insert and exact-binding lookup. Only the insert that
commits a new intent may call Projects to acquire the hold. No transaction
spans the owner call, and status reads do not modify either database.

The scoped `owner-handwritten-query` ast-grep rule inspects production Rust
calls to the direct SQLx query APIs, including ordinary qualified calls inside
macro arguments such as Storage's `with_pool!`. It does not expand macros,
interpret custom builder expressions, follow aliases or track the provenance
of runtime strings.
Review those seams too. Keep handwritten exceptions on the exact call in the
named store and list the reason here; do not exempt an entire store.

The `lint` job runs the rule's fixtures and scans the owner source roots. To
make the same checks locally, install the pinned tooling with
`bun install --frozen-lockfile` and run from the repository root:

```sh
bunx --no-install ast-grep test --config tools/ci/ast-grep/owner-queries/sgconfig.yml --skip-snapshot-tests
bunx --no-install ast-grep scan --config tools/ci/ast-grep/owner-queries/sgconfig.yml
```
