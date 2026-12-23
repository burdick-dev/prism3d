# Storage local location registry

`registry::LocalRegistry` is an in-process slice of [#616][issue]. Its SQLx
baselines under `migrations/sqlite/` and `migrations/postgres/` start the same
Storage-owned history on fresh databases. Use a dedicated PostgreSQL database or
a private SQLite file on local persistent storage, not inside a managed root.
Neither the release nor Projects starts this registry.

The `registry` feature is enabled by default. A caller that only opens
descriptor-relative files, such as the standalone Filament document reader,
can disable default features without linking the registry's database code.

Trusted deployment code supplies a map from root keys to dedicated, existing
directories. An explicit registration of a new key requires an empty directory;
the caller must ensure the intended root is present before enrollment. Storage
does not create directories or reuse an existing marker, including a Projects
marker. Registration claims the name and root key in the database before
publishing a Storage marker without replacement. It verifies the marker before
committing the row.

The [v1 `LocationId`][v1] is independent of both the display name and the marker
UUID. A rename compares the observed edit revision and changes only the name and
revision. Reopen looks up the saved key and verifies the saved marker using the
descriptor-relative filesystem primitives. An unreachable path is unavailable;
a reached directory with a missing or different marker is the wrong root. The
opened descriptor pins the checked directory; reopen never initializes or
falls back. This verifies the identity of a dedicated root, not the integrity
of its contents or the history of a cloned marker.

The database and filesystem cannot commit together. A crash or cancellation
after marker publication can leave an unregistered marker. Registration refuses
that directory rather than adopting, overwriting or deleting its marker. There
is no automatic reconciliation, import, retarget, move or delete in this slice.
No owner-facing object operations or authorization are wired, and the v1 S3
identity evidence question is unchanged.

From the repository root, run `cargo test --locked -p prism3d-storage` with
Docker available. The registry tests run the same scenarios against fresh
file-backed SQLite databases and fresh PostgreSQL databases in the shared
disposable Testcontainers harness.

[issue]: https://github.com/burdick-dev/prism3d/issues/616
[v1]: ../../docs/development/storage-objects-v1.md
