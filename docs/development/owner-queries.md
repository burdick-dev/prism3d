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
| Filament `printer_places::store::notify_places` | The existing PostgreSQL notification is sent in the same transaction as the display changes. |
| Filament `recent_prints::store::save_summaries` | The PostgreSQL display row type decodes a JSON batch for a single upsert. |
| Filament `spoolman::numbers::{vendors, filaments}` | Preserve first spelling per folded key and correlate results to their exact input positions, including duplicates, using `DISTINCT ON` and `WITH ORDINALITY`. |
| Filament `tailscale::store::upsert_devices` | One typed JSON recordset upserts the observed devices and their native `inet[]` addresses. |
| Filament `tailscale::store::remove_old_addresses` | `DELETE USING` consults the current device and compares against the networks in its `inet[]`. |
| Filament `trusted_proxies::store::trust_serve` | Expand ordered network candidates into one exclusion-aware insert and return only added proxies. |
| Host Identity `bootstrap::freeze_roster`, `profiles::{lock_join_codes, lock_enrollment_roster}` | Table locks serialize nomination, code rotation, and enrollment even when there is no existing record to lock. Preserve their lock order. |
| Host Identity `sign_in::passkey_store::hold_for_use` | One query combines `FOR SHARE` of the profile and `FOR UPDATE` of the passkey; SeaQuery supports one row-lock clause. |
| Host Home Assistant `store::SavedConnection::hold_credentials` | `SET LOCAL statement_timeout` bounds server-side lock waits without changing the transaction lifetime. |
| Host `source_configuration::store::acquire` | A read-committed transaction with a server-side statement timeout and a `FOR SHARE` lock holds the verified source until its consumer finishes. |
| Projects `library::managed::store::select_initial` | Generate the settings revision in PostgreSQL only if the owner still has no default. Binding and initial selection share the settings row lock. |

The SQLite owner ports supply and test the corresponding dialect expressions
and transaction behavior. In particular, PostgreSQL binds UTC timestamps with
its native timestamp codec. A SQLite port must prove fixed UTC storage and
chronological ordering as well as round-tripping the instant. The separate
read-only Filament catalog and the reviewed `.sql` migrations are not owner
runtime queries.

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
