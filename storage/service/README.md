# Storage local registry and write preparation

`registry::LocalRegistry` is an in-process slice of [#616][issue]. Its SQLx
migrations under `migrations/sqlite/` and `migrations/postgres/` keep the same
Storage-owned history on fresh databases. Use a dedicated PostgreSQL database or
a private SQLite file on local persistent storage, not inside a managed root.
Neither the release nor Projects starts the registry or prepares writes with it.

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
that directory rather than adopting, overwriting or deleting its marker.

## Private write preparation

`LocalRegistry::writes` binds a preparation handle to a trusted, release-supplied
v1 `OwnerAccess`. Each call checks that exact grant before looking up the
owner's `WriteId`. The reservation saves the expected size, SHA-256, destination
and a Storage-assigned candidate ID in one transaction with the capacity charge.
An identical retry returns saved progress, not a fresh allocation. A changed
request conflicts.

New reservations sample available space on the verified root. One durable
budget row serializes charges from all owners and roots, including roots that
share a volume. The admission rule subtracts a headroom allowance and counts
the full charge even if those bytes are already on disk or on another volume.
This conservative bound is not a quota policy or a guarantee against external
writes. Keep managed roots private to Storage and deploy a single database for
them. Reservations in this slice are not refunded.

Staging claims the reservation before opening an exclusive private file relative
to the pinned root. Only a complete, synced file gets a `Staged` receipt. If a
known stream failure is cleaned up and the reservation restored, the same ID can
stage again. Cancellation or an ambiguous filesystem/database outcome can leave
an unresolved attempt; status returns `Uncertain` and staging cannot replace
it. Verification reopens the saved candidate under the verified root and checks
its exact length and SHA-256. A local file stamp also detects substitution of
that candidate, even with equal bytes. If a remount changes the stamp, or the
original candidate cannot be established, verification fails closed. The stamp
is not evidence against privileged editors or cloned filesystems.

`Verified` records preparation, not current readability or a live owner
reference. This slice does not implement `ManagedObjects`, publish an `ObjectRef`,
or provide range reads, abandon, release, restore reconciliation or physical
reclaim. It does not change Projects, enroll an S3 bucket or decide S3 identity.

From the repository root, run `cargo test --locked -p prism3d-storage` with
Docker available. The registry and write tests run the same scenarios against
fresh file-backed SQLite databases and fresh PostgreSQL databases in the
disposable Testcontainers harness.

[issue]: https://github.com/burdick-dev/prism3d/issues/616
[v1]: ../../docs/development/storage-objects-v1.md
