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
| Filament `machines::occupancy::store::latest_observations` | `FETCH FIRST … WITH TIES` must retain all observations sharing the latest timestamp so uncertain evidence cannot charge a spool. |
| Filament `machines::occupancy::store::queue_reconciliation` | Extract the machine from usage evidence and cast it to UUID before matching pending records. |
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
