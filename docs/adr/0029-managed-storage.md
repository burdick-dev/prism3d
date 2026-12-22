# Share managed file storage without sharing ownership of records

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-22

## Context and Problem Statement

Projects already manages filesystem roots and S3-compatible buckets. A standalone printer installation needs somewhere to keep media and observation archives without installing Projects. How can the workshop manage space across these uses without giving one module access to another's files?

## Decision Drivers

- A fresh installation must work with local persistent storage and no storage account.
- Several modules can fill the same volume. No single app knows how much space the others have committed to use.
- Only the domain that owns a record knows who can read it and when its contents may be discarded.

## Considered Options

- Keep storage management inside Projects.
- Share backend libraries but let each module manage its own locations.
- Register one Storage module per installation.

## Decision Outcome

Register **Storage** once in the [release executable](0010-running-services.md#the-services). It is an in-process platform capability, not a separate server, frontend app or product. Extract the reusable location registry, destination checks, credential handling and filesystem and S3 adapters from Projects.

Storage owns its metadata in [its own database](0007-schema-migrations.md). It manages file and object bytes, not other modules' databases. In particular, it does not store live SQLite files, run time-series queries or decide which business records to retain.

### Locations and access

Use a managed local directory by default. A deployment may expose additional dedicated roots, including a mounted NAS, or an Admin may register an S3-compatible bucket. Verify access and destination identity before use. A missing mount must not turn into writes to the local directory underneath it. Never silently redirect a read or write to another location.

Give each object a stable ID independent of its current location. Bind it to an owning module and a named location with its own stable ID. Changing a default affects new allocations only. Renaming a location or rotating credentials must not retarget it. Do not remove a location while bindings or pending operations remain.

Modules use a versioned contract to reserve space, write and verify content, read it and release references. Scope operations to the calling module. An object ID, digest or location ID is not permission to read or delete anything. The owning module checks the caller's access. Storage administration does not grant access to private files. Browsers never supply arbitrary server paths or receive saved storage credentials.

### Who decides what to keep

| Owner | Domain decision | Storage responsibility |
|---|---|---|
| Projects | Membership, revisions, provenance, manifests, pins and production holds | Store and verify content-addressed bytes at the project's bound location |
| Machines | Which job a timelapse belongs to and who can view or discard it | Store the media and support authorized transfers |
| Observations | Which sessions to capture, archive format, completeness and expiry | Store the [compressed archives](0013-sampled-readings.md#optional-session-archives) separately from the time-series database |

For example, a printer can write a session archive to a NAS while Projects keeps its files locally. Clearing a graph does not release the archive. Deleting an archive does not delete the print record.

### Automatic storage tiering

A location says **where** bytes live. A reusable storage policy names the primary location and optional rules for moving eligible content to another location by age or capacity pressure. Without a rule, content stays where it was written. Moving bytes is neither a backup nor authorization to expire a record.

For example, a policy can keep finalized print captures on local SSD for 30 days, then move them to a mounted NAS. The print's archive link, permissions, fidelity and expiry date do not change. Thirty days is an example, not a required retention period.

The owning module assigns a policy and identifies what may move together. Never move an active capture or split a location-bound collection. Projects must use its [whole-project move](0023-project-app.md#multiple-storage-locations), not independent rules on individual blobs.

1. Check the rule and the owner's permission to move the content. Reserve destination capacity, copy in the background and verify size and content hashes. Reads continue from the source.
2. Recheck the policy, ownership, source binding and destination identity before switching. If anything changed, stop and reconcile. For an independent object, atomically switch its location in Storage. For a collection, the owner's binding change is the point at which the new location becomes authoritative.
3. Release the old copy only after the switch is durable and no reader, shared reference or pending operation needs it. A retry after a restart must resume the same move, not create a second logical object.

If the destination is offline, full or fails verification before the switch, keep serving the source and report the deferred or failed move. If it goes offline after the switch, report the content as unavailable rather than serving an unverified old copy.

### Capacity and recovery

- Storage reports location health, managed usage, configured quotas and available space where the backend exposes it. Unknown capacity is not unlimited space. Keep this accounting distinct from a project's [referenced payload size](../development/README.md#referenced-storage-usage).
- Account for concurrent reservations and leave room for database writes on shared volumes. If a write cannot fit, report the failure to the owner. An interrupted recording is incomplete, not a successful archive. Never delete unrelated files to make room or block machine control on cleanup.
- The owner decides when to release a reference under its retention policy. Storage reclaims bytes only after checking that no reference, reader or pending operation still protects them. A quota, age, missing module or unreachable owner is not permission to delete.
- Storage and the owner commit separately. Use stable operation IDs so interrupted writes, moves and releases can be reconciled without duplicating allocations. Publish a reference only after verifying the bytes. If ownership is uncertain after a crash or restore, suspend reclamation and report the discrepancy.

### Snapshot handoff

For an [installation snapshot](0006-helm-and-compose.md#snapshots-for-external-backup-tools), Storage supplies its registry and a manifest of the exact object versions, locations, sizes and checksums that the captured records reference. Provide stable, readable bytes until the external tool releases the snapshot. Stage a copy if a backend cannot preserve the selected version. A list of mutable paths is not a snapshot.

For example, if a capture moves from local disk to a NAS during an external copy, the snapshot must still resolve the version it listed. Tiering and cleanup must respect outstanding snapshot references across restarts. Releasing a snapshot removes only its own protection; it does not authorize deleting the live archive.

### Consequences

- Standalone and bundled releases share one placement and capacity policy without requiring Projects or a storage server.
- Storage adds a metadata database and a recovery boundary. A failed destination affects all content bound to it; unrelated locations must remain usable.

### Confirmation

- Start a standalone release without Projects, S3 or a network mount. Write and restore an archive using the local default.
- Test disposable filesystem and S3 locations, including a missing mount, credential rotation, a default change during transfer and an interrupted move. Preserve [Projects' existing guarantees](0023-project-app.md#multiple-storage-locations).
- Trigger age and capacity rules with a controlled clock and quota. Check that an active capture stays put, a changed policy prevents a stale switch and a failed copy leaves the source readable. Restart on both sides of the switch and read the same bytes through the original archive link.
- Exercise simultaneous writes near a quota, a full volume, duplicate release, an active reader and a restore with an older owner database. Verify that protected content survives and that one module cannot read or release another's objects.
- Take a snapshot, move an archive between tiers and restart before releasing the snapshot. Verify the external copy against the original manifest and confirm that release leaves live references intact.

## Pros and Cons of the Options

- **Projects as the storage manager** reuses existing code but makes unrelated releases depend on the project library.
- **A library per consumer** shares adapter code but duplicates credentials, quotas, backup procedures and cleanup decisions for the same destination.
- **One Storage module** coordinates those operations across the workshop. The cost is an explicit contract and recovery work across independent stores.

## More Information

[Snapshot handoff](0006-helm-and-compose.md#snapshots-for-external-backup-tools), [storage settings](0011-settings.md#managed-storage) and [workshop permissions](../development/workshop-permissions.md) apply to every release. Today's Projects adapters and [timelapse storage](../development/README.md#timelapses) describe the starting point, not a requirement to move existing data implicitly.

## Amendments

While this record is proposed, edit it in place. Once accepted, follow the [amendment rules](README.md#immutable-once-accepted).

None.
