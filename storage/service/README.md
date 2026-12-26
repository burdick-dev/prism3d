# Managed Storage locations and objects

`registry::LocalRegistry` is the in-process Storage owner from [#616][issue].
Its SQLx
migrations under `migrations/sqlite/` and `migrations/postgres/` keep the same
Storage-owned history on fresh databases. Use a dedicated PostgreSQL database or
a private SQLite file on local persistent storage, not inside a managed root.
Projects in fresh installations uses this registry for managed destinations.

The `registry` feature is enabled by default. A caller that only opens
descriptor-relative files, such as the standalone Filament document reader,
can disable default features without linking the registry's database code.

Trusted deployment code supplies a map from root keys to dedicated, existing
directories. Fresh registration requires an empty directory; the caller must
ensure the intended root is present before enrollment. Storage does not create
directories. Registration claims the name and root key in the database before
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

## Fresh local deployment enrollment

`LocalRegistry::initialize_fresh_local` lets trusted release composition supply
a stable ID for a fresh, private destination. The first call requires an empty
directory. On an exact retry it verifies the saved `.prism3d-storage` marker
without reinitializing, even if the destination now contains files. It does
not adopt a legacy directory or recover an unregistered marker. An offline
or replaced directory stays unavailable.

An exact retry matches the original ID, key and trimmed name. It returns the
current location metadata only after rechecking the saved marker. Renaming the
display label does not change enrollment intent. Neither enrollment nor
administrative probing returns a directory or object handle.

**Deployment establishes and maintains custody, not marker verification.**
Keep the root and managed entries private to Storage and exclude external
changes, directory substitution and overlapping roots. If native working
directories are exposed for editing, isolate that access from the markers and
managed candidates. A copied marker can impersonate the original root on
reopen, and a pinned descriptor cannot stop outside writes. Do not enroll or
reopen a destination when custody is uncertain.

## Local object lifecycle

`LocalRegistry::objects` binds an internal handle to a trusted, release-supplied
v1 `OwnerAccess`. `LocalRegistry::owned_objects` uses the same adapter and
shares the registry and reader leases when the port must outlive a borrow.
Each call checks that exact grant before looking up an owner's write, object
or release ID. The reservation saves the expected size,
SHA-256, destination and a Storage-assigned candidate ID in one transaction
with the capacity charge.
An identical retry returns saved progress, not a fresh allocation. A changed
request conflicts.

### Capacity and quotas

`Admin::capacity` verifies the destination and reports managed-object charges,
pending allocations and the optional quota. These are not a project's logical
payload totals or a promise that a later reservation will succeed. Each write
costs at least 4 KiB. Trusted composition can set a local limit in bytes with
`LocalRegistry::with_local_quota` for a configured root key. Supply the same
limits on every open. A lower limit blocks new charges, not exact retries.
Buckets require a configured budget and have no filesystem space reading.

Storage migration 15 keeps the deployment ceiling and adds an optional Admin
quota and low-space warning to each destination. Existing locations start with
neither. `Admin::capacity_settings` returns the saved values, location revision
and a separate result for verified capacity. `Admin::edit_capacity` changes
one setting at that revision. Refresh on conflict; after an uncertain result
read the saved settings before deciding whether to retry.

An Admin quota must be positive and cannot exceed a deployment ceiling.
The smaller limit applies if the deployment later lowers its ceiling. A new
reservation checks both limits in the same update that charges the location.
Lowering the quota below current charges frees nothing and leaves previously
accepted work intact. Clearing the Admin quota never clears a deployment limit.

`CapacitySettings::warning` and the [warning source](../../docs/development/module-contracts.md#storage-warnings-v1)
use the same `available_bytes()` value as tier previews. Warnings are Off,
a fixed number of remaining bytes (GiB in Settings), or a whole percentage
of the effective limit (1–100). Compare at or below the threshold without
rounding. A percentage needs a positive limit. Switch to Off or a fixed
threshold before removing the last limit. If deployment changes remove it,
the saved percentage remains visible but cannot be evaluated. A warning does
not reserve space, move data or depend on notification delivery.

Local writes must fit both the destination quota and the available disk space.
Storage leaves 64 MiB for database and metadata writes. It subtracts pending
allocations across owners and roots on the same filesystem, not charges for
completed stages already reflected in free space. A completed stage moves
out of the pending total when its receipt commits, but remains charged to
the quota. Publication and logical release never refund quota.

Storage reads outstanding charges before sampling the verified directory.
A concurrent local reservation changes the admission revision, forcing
another sample rather than committing against stale free space. The check
compares current filesystem device IDs, never saved mount numbers. An
unverified peer counts against the target conservatively; an unverified
target cannot admit writes. Keep roots private and stable under one registry.
This does not coordinate external writers or separate filesystems backed by
the same thin-provisioned pool.

### Saving and assigning policies

Storage migration 10 starts with no policies or assignments. It does not
change any existing location, default, reservation or publication. These
in-process capabilities do not start a worker or expose a Settings screen.

Only `Admin` can list, save or remove named policies. Tiers must be distinct
enrolled locations. Saving does not require the backend to be online; preview
and eventual transfer must verify it separately. Thresholds are nonnegative
signed 64-bit counts of nanoseconds or bytes. Values outside that range are
rejected, not rounded. A policy protects its locations from removal.

The owner supplies a stable `PolicySubject` within its own namespace. Storage
records the assignment, not the subject's membership or access rules. The
owner must check those before submitting a selection. An assignment accepts
one exact policy revision. Edits, including renames, require fresh acceptance:
`policy_assignment` still returns the prior selection, but `resolve_policy`
and `preview_assignment` report `Conflict` until the owner replaces it.
An owner can withdraw a stale selection. Each change has its own revision,
so withdrawing and reassigning the same policy does not revive earlier work.
An assigned policy cannot be removed, even if the owner is offline.

For a whole-project move, call `LocalObjects::hold_assignment` only after
copying and verifying all bytes. Keep the returned guard through Projects'
final metadata commit, then drop it immediately. It prevents edits to the
accepted policy and replacement or withdrawal of the selection. SQLite
reserves the Storage writer, so do not call back into Storage while holding
the guard. Projects still checks its own authority and bindings.

### Previewing a tier transition

`LocalObjects::preview_tiering` evaluates one owner-selected unit at a
supplied instant. This internal preview does not save policy, reserve space,
copy bytes, change a binding or release anything. It is not a scheduler.
Only supply a policy assigned by the owner, not a browser-provided rule.

- The initial location applies to new allocations. Without an explicit
  transition, existing data stays put. Active captures always stay put.
- An age rule starts at the owner's finalization or collection eligibility
  time, not a file timestamp. A capacity rule compares the source's remaining
  admission budget with a byte threshold. Both include equality.
- Supply a whole location-bound project as one collection of exact live
  references. Repeated references to a version count once. Different versions
  with identical bytes count separately. An estimate assumes fresh copies;
  it gives no credit for possible reuse or future cleanup.
- A blocked preview identifies the affected location and reason, including
  missing roots, uncertain bucket custody and insufficient destination space.
  A positive preview checks metadata and capacity, not payload integrity.

The owner remains responsible for a complete selection. A preview is not
authorization to execute a move. Any transfer must independently reserve,
copy, verify and recheck the current policy, ownership and bindings before
switching. Projects must switch the entire project, not individual objects.

### Preparing a private tier copy

Migration 11 adds `storage_transfers`. An owner can prepare one independent,
finalized version under its accepted assignment. This is an internal operation,
not a scheduler or a way to move individual members of a project. The owner
must authorize the selection, exclude active captures and journal the exact
`TransferRequest` with a fresh ID in its write namespace. Finalization times
are stored as nonnegative signed 64-bit nanoseconds since the Unix epoch.

`reserve_transfer` checks the rule, live source and destination budget. The
transfer record, private candidate and destination charge commit together.
An exact retry finds that reservation even if it used the last free slot.
No second transfer can claim the same source. `transfer_status` reports
historical progress, not a current integrity or authorization decision.

`copy_transfer` streams from a protected reader and verifies the destination
length and SHA-256. If interrupted, retry the same operation:

| Last confirmed state | Behavior |
| --- | --- |
| Reserved | Copy only from the original live version and binding. |
| Staged or verified | Verify the same candidate again, never overwrite it. |
| Staging without a confirmed result | Report `Uncertain`; keep the charge and do not repeat I/O. |
| Switched | Return the saved result without opening either backend. |

The owner cannot publish or abandon the private copy through the ordinary
write port. The source stays authoritative until `switch_transfer` succeeds.

### Switching a finalized version

Migration 12 adds a nullable backing object ID to the original publication.
Existing publications keep serving their own bytes. The owner must confirm
the selection is still authorized before requesting a switch. Storage opens
the source and rechecks the destination bytes, then conditionally sets the
backing ID in one statement against the live publication, verified candidate,
transfer request, policy and owner assignment. The original `ObjectRef`,
write receipts and owner release path do not change.

After an ambiguous result, check `transfer_status` with the exact request.
`Verified` still needs an authorized switch; `Switched` is a historical
receipt, not proof of current availability. Admitted readers keep their
original version. New reads use only the selected backing, even if it goes
offline. Neither a switch nor a release frees either charge. The private
copy is not independently publishable or releasable.

### Retiring transferred bytes

Migration 13 starts **both** physical placements as retained, even for
old switches and releases. `reclaim_tier_local` requires the exact owner
grant, transfer request and one explicit retirement decision:

- `TierRetirement::Source` requires a durable switch. Storage verifies the
  replacement again and holds it through removal of the old local file.
  This does not release the logical version. New reads still go to the
  selected destination with the original reference.
- `TierRetirement::Backing(release_id)` additionally requires confirmed
  source retirement and the matching logical release. A caller cannot use
  a release for a different version, even one with identical bytes.

Each operation obtains a fresh `ReclaimCoordinator::fence_tier` and rechecks
the journal under it. An ordinary release fence is insufficient. Both
placements use the same exclusive local file verification and crash-recovery
rules as [ordinary reclamation](#reclaiming-a-released-local-version).
Only the transaction that records completed removal credits that location.
Keep the transfer and both write receipts for retries. Never infer a credit
from a missing file, a switch, a policy change or the end of a snapshot.

**No package enables physical removal.** Until the installation can prove
independent restore history, owner decisions, transfers and snapshot holds,
the default fence refuses cleanup. There is no bucket delete operation.

### Running an owner’s tiering worker

`LocalObjects::run_tiering` is an opt-in background loop for independent
versions. The release must pair the owner’s grant with its `TieringOwner`,
supervise the task and signal shutdown before joining it. The Workshop
with [managed clips](../../docs/development/README.md#managed-clip-transition)
does this for Machines. Projects must use its verified whole-project move.

After each nonzero interval the worker asks for at most one journaled intent.
The owner selects fairly, controls retry timing and supplies a permit for
the exact finalized version. Storage checks the policy and reserves only for
new work. It resumes confirmed progress without repeating an upload, obtains
fresh owner approval before switching, and reports the result against the
same request. Shutdown waits for the current attempt and report.

- `Stay`: no move was due or the owner excluded new work, such as an active capture.
- `Blocked`: the report names the failed step and `StorageError`, not a backend
  path or credential. Lost eligibility after reservation is a block, not a
  completed skip. Keep the intent and charge until reconciled.
- `Switched`: the switch committed, possibly on a previous attempt. A lost
  report can be replayed even when the destination is offline.

A blocked item does not stop the loop. If the owner cannot select or durably
record a result, the loop returns that error to its supervisor. Restart with
the original journal and a fresh process grant, never a replacement write ID.

### Staging and publication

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

`Verified` alone is not a live reference. First publication reopens the saved
root and the exact verified candidate, checks its identity and length, then
commits the live reference and the receipt in one metadata update. There is no
rename or second copy. An exact publish retry returns the historical `ObjectRef`
even during an outage or after release; it does not make the reference live again.

Range reads validate the exact live reference and bounds, including an empty
range at EOF. One registry-owned reader lease stays with the opened descriptor
until both the stream and any blocking read finish. Admission rechecks liveness
with the lease held. An idempotent logical release tombstones the live reference:
it denies new readers but does not stop already admitted readers or remove bytes.
The reader count is process-local. Local verification, first publication and
range reads also hold a shared advisory lock on the candidate file. Storage
checks the directory entry again under that lock. An exclusive holder or a
filesystem that cannot grant the shared lock makes the operation unavailable;
Storage does not wait or switch roots. Use a filesystem with working advisory
locks across all participating handles. These locks do not protect against
outside writers that ignore them. The private-root requirement still applies.

An exclusive lock alone is **not** permission to delete. It says nothing
about owner references, transfers, snapshot pins, restore history or S3.

### Reclaiming a released local version

**Disabled in the packaged release.** Ordinary `release` never deletes a
file. Neither the v1 owner port nor location administration exposes a delete
operation. Storage's internal `LocalObjects::reclaim_local` needs the original
owner grant, the exact release and a separate `ReclaimCoordinator` installed
by trusted composition. Without that coordinator it returns `Uncertain`.
There is no age-based sweep, deletion on capacity pressure or S3 removal.

The coordinator must independently reconcile the installation histories,
owner's committed last unlink, shared references, holds, writes, transfers
and snapshot pins. It must prevent new uses, other removals and restore
through completion, including late I/O after cancellation. A matching
lineage or journal alone is not proof. Missing owners and incomplete or
divergent histories must suspend cleanup. Do not wire a coordinator until
the release can enforce these guarantees across restarts.

Storage rechecks the release under that fence, verifies the bound root,
locks the single-link file exclusively without waiting and checks its
identity, size and digest. Migration 9 tracks three states on each write:

| State | Retry with the same release and a fresh fence |
| --- | --- |
| Retained | Require the exact file. Absence is ambiguous. All earlier releases start here. |
| Removing | The verified intent committed. Recheck and remove only that file if still present, sync the directory and confirm absence. |
| Removed | Return success without another unlink or credit. |

Only the transaction recording `Removed` returns the managed charge. The
write and release receipts survive. This is not a measurement of filesystem
space freed. If an operation is interrupted, retry the original request:
never substitute a file, root or new release ID.

### Installation snapshot pins

`LocalRegistry::snapshot` supplies the [registry database image](../../docs/development/snapshots-v1.md#owner-images-and-inventories)
from the existing registry, not a second catalog. Bind its expected lineage
from independently established recovery evidence. The registry image includes
holds that existed at the cut, not a new claim for every catalog entry. The
business owners select versions; the separate pin port protects that set.

`LocalRegistry::snapshots` implements the private
[`SnapshotStorage` port](../../docs/development/snapshots-v1.md) on the same
registry. This is **not** a backup command or a complete installation snapshot.
Host must still coordinate the owner exports and publish the complete manifest.
An owner grant, a Storage Admin role and possession of the manifest are not
snapshot authority.

Trusted composition binds a fresh `StorageScope` audience and supplies
`SnapshotCustody`. Its permits must establish the current installation,
timeline and Storage lineage independently of the stores being checked.
They must hold authority against revocation and restore for each operation,
including each read. Use `PinMode::Capture` only under the original coordinated
capture fence. On restart use `Reconcile`: a missing receipt or incomplete
selection cannot be repaired by taking a new cut. A database match alone
does not demonstrate that the installation was restored consistently.

Migration 14 records each snapshot ID once. The selection fingerprint covers
the contract version and ordered owner, object, length and digest tuples.
The set moves through these states:

| State | Meaning |
| --- | --- |
| Claimed | The request ID and selection are bound. An interrupted selection cannot be retried against newer publications. |
| Protected | Every exact physical version was selected in one transaction. Cleanup is blocked but reads are not yet admitted. |
| Ready | All selected bytes were reopened and verified. This is a Storage receipt only, not Host readiness. |
| Released | New reads are fenced and only this snapshot's pins are gone. The ID cannot be reused. |

The SQLite writer or PostgreSQL publication locks order selection against
ordinary release and tier switches. No backend I/O spans that transaction.
The journal retains the captured location, physical object ID and file or
bucket stamp, not paths or credentials. A tier change never redirects an
existing pin. A pin on the old placement blocks its retirement; one on the
new placement does not block cleanup of the old one.

Each open verifies the exact bytes and rechecks admission with the descriptor
held. Local readers keep the shared file lock. Bucket reads use the same
exclusive deployment custody, immutable keys and verified, bounded scratch
copies as ordinary reads. Do not use a bucket that allows outside overwrites
or deletion. Missing or changed bytes fail closed. Release is idempotent and
does not revoke an admitted reader, release the live publication, refund a
charge, or permit a physical delete.

### Recovering a reservation

After a lost reply, retry the same request under the original owner and write
ID. A new ID would be a new allocation. Only an explicit `abandon` fences
publication of an unpublished write. The write ID and receipt survive restart.

| Evidence when the write is abandoned | Capacity outcome |
| --- | --- |
| Never staged, or Storage confirmed the attempt was discarded | Return pending space and quota once. |
| Staging still in flight or its outcome is unknown | Keep both charges. A late confirmed discard can still return them. |
| Complete candidate, including a late completion | Keep the quota charge. The bytes are no longer pending and cannot be published. |

The transaction that first records **both** abandonment and the absence of a
candidate returns the reservation, in either order. A discarded attempt without
abandonment stays reserved for retry. Migration 8 applies the same rule to
existing receipts. Neither a timeout, an offline destination nor an application
restart proves that I/O stopped. Abandonment never deletes physical bytes.

## Administration and fresh S3 enrollment

`registry::settings` is the shared Settings protocol, not a second Storage
server. In the split-process release it is mounted at `/api/projects/storage/admin`
when Projects is installed, otherwise `/api/storage/admin` on the host.
Both `GET` and `PUT` require Host Admin admission. The overview is private
and contains only named destinations, health, capacity and the policy catalog.
Keys are input only. Numeric byte counts are decimal strings.

The migration 16 workshop suggestion starts at the initial local destination.
Changing it only proposes a starting point for new policies. The suggestion,
each location and each policy have separate edit revisions. The Projects
adapter uses the Projects settings revision for removal and new-project
defaults, locking the owner projection and checking live references. Do not
use a destination’s display name, the workshop suggestion or a stale browser
cache to choose an existing record’s location. A successful edit returns 204;
refresh before submitting another change. A lost reply is not a reason to
replay a credential or approval request.

Trusted composition binds `Admin` to the current Host Identity interface.
Checking `Administer` precedes destination validation, lookup and probing, and
paths, bytes and stored credentials are not returned. Host supplies a
point-in-time decision, not a permission lease through I/O or commit. An Admin
request is never an owner grant.

Local persistent storage needs only a deployment-configured private directory and
a Storage database outside the managed roots. An installation can additionally
configure an explicit S3 endpoint, region, fresh dedicated bucket, byte budget,
custody provider and external deployment key. Admin selects the approved slot;
arbitrary endpoint URLs and ambient credentials are not part of the Admin API.
Enrollment claims the name and address in the registry before conditionally
creating a marker in an empty bucket. An existing marker is never adopted, and
an unconfirmed enrollment stays unavailable for objects once marker PUT may
have started. A proven pre-PUT refusal drops only that attempt's pending claim.
A rename changes only
the display name and edit revision. Rotation must verify the same marker with
the proposed pair and compare the edit revision. Probe and rotation prove
read access to that marker, not permission for future PUTs. Each real upload
uses a conditional PUT and fails closed without publishing if the provider
denies it. Rejected rotation leaves the original binding and credentials intact.
The deployment key encrypts
saved credential pairs and binds them to their location and marker.

**The deployment must exclude bucket deletion, replacement, endpoint retargeting,
and outside writes during Storage operation, including unacknowledged backend
I/O.** An address fingerprint witnesses configuration, and the remote marker
witnesses enrollment. Neither is a request-scoped pin or proof against a cloned
marker. Do not enable a provider or deployment that cannot establish that
exclusion through `BucketCustody`; absence of custody and known ambiguous
restore fail closed. The deployment must select HTTPS unless it explicitly
opts into HTTP on an isolated trusted private network. Storage only
uses `ListBucket`, `GetObject` and `PutObject`; deployment manages the bucket
lifecycle separately.

S3 stages one private candidate per write with conditional no-overwrite uploads.
It does not serve `Range` responses directly. It retrieves and hashes a bounded
private whole-object copy before publication or opening a reader, then serves
only the requested logical bytes from that descriptor. The adapter supports
up to 5 GiB per object (the S3 single-request PUT limit), four concurrent
scratch copies per registry, and two per owner. Scratch preallocates local disk
while preserving database headroom. Permits remain charged through late I/O. A stage
can return to its exact reservation only when no candidate PUT began; uncertain
attempts remain fenced. A provider or bucket failure never falls back to local
storage.
The S3 budget comes from trusted deployment configuration because the S3 API
does not report free space. The [reservation recovery rules](#recovering-a-reservation)
apply here too: a failed response after a possible PUT is not a confirmed discard.

`LocalRegistry::objects` implements the v1 `ManagedObjects` port. Local
file locks do not fence remote readers or establish restore history.
Pre-Milestone 1 Library import and namespace adoption are not supported.

From the repository root, run `cargo test --locked -p prism3d-storage` with
Docker available. The same owner scenarios exercise fresh file-backed SQLite
and PostgreSQL, using disposable directories and RustFS buckets.

[issue]: https://github.com/prism3d-app/prism3d/issues/616
[v1]: ../../docs/development/storage-objects-v1.md
