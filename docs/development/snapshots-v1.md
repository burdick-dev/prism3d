# Installation snapshot participation v1

[`snapshots_v1`](../../crates/contracts/src/snapshots_v1.rs) is the private, in-process Rust handoff from [#535](https://github.com/prism3d-app/prism3d/issues/535) for the runtime in [#622](https://github.com/prism3d-app/prism3d/issues/622). It defines request → ready → copy → release under [ADR 0006](../adr/0006-helm-and-compose.md#snapshots-for-external-backup-tools), [ADR 0010](../adr/0010-running-services.md), [ADR 0013](../adr/0013-sampled-readings.md), and [ADR 0029](../adr/0029-managed-storage.md#snapshot-handoff). It is not a Projects revision snapshot, an endpoint, or a backup service. It does not open databases, schedule backups, choose a destination, manage keys or restore anything.

## Authority

An installation snapshot can contain more private data than any single screen, ordinary module grant or workshop role can read. The trusted deployment adapter must explicitly authorize installation backup and access to the underlying private data. An admitted profile, ordinary workshop or location Admin grant, Projects membership, Storage owner grant, or Observations series grant is not installation snapshot authority. Deny if that authority or its current validity cannot be established. Do not infer it from access to the installation, a snapshot ID, a manifest, a checksum or any user-supplied header.

- The release wires distinct `ScopeIssuer`/`ScopeAccess` pairs for the handoff, each registered data owner's `SnapshotOwner` port, and Storage's `SnapshotStorage` port. Only trusted deployment admission or Host coordination gets the corresponding issuer. An independently minted pair does not match, even with identical identities and action.
- Verify exact scope before resolving names, disclosing state or mutating anything. `HandoffScope` binds one installation/history/request and one action; a read also binds the whole image or pin descriptor. Status can disclose a complete private inventory, so request, status and release require scope over the entire snapshot. Read authorizes only the specific listed artifact. Recheck current applicable authority before disclosure or effects and keep it ordered with access revocation; a grant check alone is not a revocation fence. Do not extend new access or continue disclosure after losing authority. Existing bytes already handed off cannot be recalled.
- `OwnerScope` binds capture/release for one owner and point, or a read of one exact image. Storage pin authority binds the complete selected set (`PinRequest`); object-read authority binds one exact pin and point. Neither grants access to an owner's live database, to ordinary owners' Storage operations, or to equipment. Do not forward the external caller's proof to owner ports. None of these proofs may be persisted, copied to backup, restored or reused across a release restart.

## Capturing and publishing

1. **Request.** Host journals a `SnapshotKey` and the release build and freezes the authoritative registered data-owner roster before collecting any reports. `SnapshotKey` identifies one recovery point in an installation history, not a timestamp or a pointer to the newest attempt. An authorized retry on the same key reconciles durable state; it neither takes another cut nor reuses the key after release, failure or lost evidence. Unknown identity with insufficient recovery evidence is `Uncertain`, not permission to create work. Bound the retry record or preserve a non-reuse fence; this contract does not choose a retention duration.
2. **Coordinate.** Use the release registration, including Host, Storage and Observations once, plus the owners the product installs. Settings owns no database; this contract does not settle whether or how standalone Automations is registered. An omitted optional owner has no report and is not on the roster. Failure to register a required owner is a composition error; an installed owner that is down stays on the roster (`OwnerUnavailable`), as does an owner whose export fails (`OwnerExportFailed`). Neither is an empty image. A module namespace is durable across normal restarts; do not reassign it.
3. **Capture.** Each owner supplies one consistent private SQLite online backup or one consistent Postgres export, and a complete inventory of the committed managed references in that same captured view. Never copy a live SQLite file. Independently timed exports or matching timestamps do not establish a common cut. Host and the owners must prove a fence or equivalent coordination across the committed views, and protection bridging reference selection and Storage pin acquisition. Merely passing the same `SnapshotKey` to all the owners does not prove that coordination; no cross-owner queries or shared transaction are authorized. If interrupted before proving the cut (including loss of that protection), fail the capture instead of filling gaps from newer data.
4. **Pin.** `CaptureSet::collect` checks the owner set and point against the frozen roster. Its request contains the exact `(OwnerId, ObjectRef)` versions, not current objects at copy time. Owners report each publication once, even when several records refer to it. `SnapshotStorage::pin` orders protection with owner release and placement changes; it reports the captured location and binds a readable immutable backend version or a privately staged verified copy. Identical selections under the same point find the same pins, independent of listing order; changed selections conflict. An empty selection still gets a receipt. An unavailable or unverified version cannot yield a substitute or a partial success receipt.
5. **Ready.** `CaptureSet::complete` checks exact Storage coverage: no missing, extra, duplicated, substituted or foreign versions. These checks do not prove the bytes or the underlying commits. Publish `Ready` only when all images, pins and the complete manifest are durably established and protected. Fence the ready commit against release and late completion (`Status::check_publish`). While capturing or after failure, the tool may get authorized status but never a provisional ready manifest or artifact stream. An interrupted or partial capture can be released. After a lost response, reconcile durable status, never infer readiness from staged files or a surviving receipt alone.

### Manifest metadata

The v1 manifest identifies the snapshot and its source installation/timeline, the product and exact build identity, each included data owner and its owner and schema versions, image ID and export format, and exact managed logical versions and captured location IDs. Every image and managed version has its logical byte count and SHA-256. A location identifies provenance, not a mutable read route. Artifact and prerequisite ordering is not authority or identity. An external representation can choose deterministic ordering but must preserve the exact descriptors and mark the manifest version explicitly.

External data and required deployment keys are identified by non-secret `ExternalDataId` and `KeyId`. Resolve those identities against separately maintained recovery configuration. Never include key or credential values, connection strings, sessions, object-store URLs, backend keys, mutable paths or process-local proof in the manifest. The manifest itself and the copied bytes are private: an owner image can contain sensitive records even though its descriptor does not.

## Copy, release and recovery

- **Copy.** Check verified `Ready` plus exact manifest membership, then protect the listed image or pin in the same decision that admits the reader. Reads serve exact logical bytes; truncation, corruption and missing/unavailable versions fail, even if another file has a matching name or location. The external tool checks byte counts and digests before treating the copy as usable. Pin resolution must continue to return the same bytes across tiering, source cleanup and normal restart until explicit release. A later unverified pin or outage must be reported, not answered with different bytes. Host must reestablish durable readiness/protection after restart before describing the set as ready.
- **Release.** Server first durably fences new readers and late readiness (`Releasing`), then resumes cleanup of this snapshot's owner images and pins, including any partial work. Keep protections for already-admitted readers until they and their backend work finish. A success means durable `Released`; a lost or interrupted response retries the same key. `Status::release_step` distinguishes first fence, resume and verified completed retry. If the state or earlier outcome cannot be established, return `Uncertain`, not a successful release inferred from missing metadata. No timeout, owner omission or failed copy substitutes for explicit release of a ready snapshot. Release is not a live reference release, a delete authorization, or a change to another snapshot's pins.
- **Divergent restore.** A normal restart preserves the history identity, recorded state and protections but rebinds process authority. A restored owner or Storage may disagree with the surviving snapshot journal even when object IDs or counters match. Before reopening handoff or permitting replay/reclaim, verify restore lineage using evidence outside the possibly rolled-back stores. Fence affected operations; rotate the timeline on divergence and reject old keys against the new history (`Diverged`). Unresolved evidence is `Uncertain`: inventory committed links, pending work, releases, and protections on both sides before removing any hold. An older owner restored alone may reference older bytes or possess stale replay checkpoints. Surface gaps and reconcile with the authoritative owner rather than substituting bytes, advancing a cursor, replaying commands or treating a restored grant or release as current. External recovery into a fresh installation uses verified copied artifacts and matching keys, not the old live handoff.

## Host adapter

[`Coordinator`](../../host/service/src/snapshots.rs) implements `InstallationSnapshots`
in process. There is no packaged listener or default grant. A deployment adapter
retains the handoff issuer, supplies a fresh `ScopeAccess` to Host and registers
one `Participant` per peer, plus Storage's independent `Pins` audience. Supply
the authoritative release and build, not the list of currently reachable ports.
`HostImage` needs a private, durable local directory (mode 0700) and the
non-secret IDs of the Host's external and key dependencies. Configure an
absolute path with no `..` or symlink components for each participant. Keep
the staging tree and its ancestors under deployment control; never accept a
path from the backup client. Only the snapshot and owner IDs select filenames.

The release must supply `Deployment`, **not** a workshop session:

- `hold` verifies the action and independent history, including evidence that
  the journal and participants have not rolled back. It excludes revocation
  and restore through the operation. Bind only one active coordinator. Drain
  outstanding I/O before replacing it. `confirm_unused` must reject an ID if
  prior acceptance cannot be ruled out independently of the Host database.
- `freeze` drains writers and keeps the whole registered set stable through
  owner capture and pin acquisition. Cover background jobs, migrations,
  placement, reference release and deletion as well as interactive writes.
  Allow the coordinator's own journal and pin writes. Set Storage custody to
  `Capture` only for this point while the cut is held; otherwise `Reconcile`.
  A local mutex alone does not fence independent processes.
- `request` waits for capture. Other authorized callers can query `status`.
  On `Ready`, copy the v1 manifest and use an exact `Open` grant for each
  listed artifact. Verify every byte count and digest externally. Release
  explicitly, including after a failed attempt. A failed or interrupted point
  cannot be retried as a new capture; use a fresh key.

The Host journal commits the frozen roster before capture, records possible
pin acquisition before calling Storage and publishes the complete inventory
in one conditional update. Record checksums detect damage, not rollback.
Reopening a ready point checks the original images and exact Storage receipt,
even for an empty selection. Do not reconstruct missing pins from live data.
`Releasing` prevents new copies before any staged file is removed. Retry an
interrupted release with the same key. If Storage cannot establish a prior
pin attempt, keep the fence and reconcile independently rather than guessing
from missing rows. Released IDs remain reserved.

Run `HOST_TEST_ENGINE=sqlite cargo test --locked -p prism3d-host --test snapshots`
and repeat with `HOST_TEST_ENGINE=postgres`. The suite uses real Host images,
the SQLite Storage pin port, and **test-only** peer images, including an
Observations inventory. It does not authorize production snapshots. [#613](https://github.com/prism3d-app/prism3d/issues/613)
and [#620](https://github.com/prism3d-app/prism3d/issues/620) supply Observations
and its archive inventory. [#478](https://github.com/prism3d-app/prism3d/issues/478)
tests installed recovery.

## Release custody and deferred cleanup

[`Installation`](../../crates/prism3d/src/custody.rs) binds one Host coordinator
and both Storage ports to **one** registry. Supply the independently enrolled
history and Storage lineage, the exact product and build, and real peer image
ports. Every product requires Host, Storage and Observations plus its own data
owner. Workshop requires all seven owners. A missing port is `Unavailable`,
not an empty export. Duplicate roles or namespaces cannot grant readiness.
The private handoff issuer belongs to deployment admission, not a Storage Admin.

The [deployment witness](../../crates/prism3d/src/custody/evidence.rs) must
survive rollback of **all** of those stores. It must fence the installation
against overlapping instances and restore, check authority on each operation,
track accepted IDs durably, and independently compare expected and mounted
generations for every owner. Neither a catalog UUID nor a checksum establishes
freshness. Every mutation, including background replay, must retain a `writer`
permit for its original history through completion. The capture excludes those
writers until Storage pins that exact point. Reopening a point cannot select
new pins. Stop admitting new work when Host shuts down; drain existing leases
and backend work before replacement.

| Observation | Recovery |
| --- | --- |
| `Forbidden`, `Unavailable` or missing participants | Restore authority or availability. Do not bypass admission. Check status with a fresh grant before retrying the same operation. |
| `Failed(Interrupted)` | No complete cut was published. Explicitly release partial work; use a new request ID for a new capture. |
| `Releasing` or a lost release reply | Retry release on the same key. Do not remove pins or files by hand. |
| `Diverged` or an uncertain history | Stop replay and deletion. Drain the installation, preserve evidence and rotate the timeline under independent exclusion. Reconcile each owner's links and aliases, holds, outstanding writes and transfers, and every physical pin against the new history before rebinding. Old work and decisions are not valid on the new timeline. |
| Removal returns `Conflict`, `Unavailable` or `Uncertain` | Keep the charge. Check readers, pins, owner decisions, destinations and both journals. Resume only the identical operation under a fresh fence once protections and uncertainty are resolved. Never infer success from file absence. |

The [reclamation fence](../../crates/prism3d/src/custody/reclaim.rs) requires
an independent committed decision for the exact physical version and history.
An ordinary release does not cover a tier switch. Retiring its source and
retiring its final backing require separate decisions. Only Storage's
[confirmed local removal](../../storage/service/README.md#reclaiming-a-released-local-version)
credits quota, once. No preview, timeout, switch or snapshot release does.

**Not active in the split-process packages.** They have neither an independent
witness nor a complete deployment writer fence. Do not open another registry,
install a test witness or substitute a peer for Observations. Installed
acceptance under [#478](https://github.com/prism3d-app/prism3d/issues/478)
also needs the real Observations inventory and recovery tests with all real
owners. There is no cleanup command, automatic sweep or S3 deletion.

## Owner images and inventories

Each service binds an implementation of `SnapshotOwner` to its own migrated
pool. The [shared exporter](../../shared/snapshots/src/lib.rs) knows how to
copy one database, not how to find another owner or decide which files are
live. Never use an image port independently of the coordinator's deployment
guard, original cut and release journal.

| Registration | What the image protects |
| --- | --- |
| [Host](../../host/service/src/snapshots/image.rs) | Settings, identity, grants and the journal at the cut. Never resume the journal from a backup as current authority. |
| [Storage](../../storage/service/src/registry/snapshot.rs) | The registry, policies, transfers and existing holds. Verify its lineage against the release. `snapshot` supplies this image; `snapshots` is the separate pin port. The new point's pins are acquired **after** collecting images. |
| [Machines](../../apps/printers/service/src/printers/timelapses/managed/store/snapshot.rs) | Inline recordings stay in the image. Each linked managed clip selects its exact publication, not the source of a copy, an intent, or retired media. |
| [Projects](../../apps/projects/service/src/library/accounting/snapshot.rs) | Every committed revision and retained private upload, including originals and decoded package parts. Pending tier inputs also protect already published copies at the admitted destination. Report each publication once and verify the recorded size. Exclude unfinished writes, abandoned copies without other references and pending releases. |
| [Filament](../../apps/filament/service/src/migrations/snapshot.rs) | Inventory, integration state, pending notices, history and identity counters. Identify the separate versioned catalog through recovery configuration. |
| [Production](../../apps/production/service/src/store/snapshot.rs) | Queue, reservations, ordering and input preparation. Projects owns the bytes and reports them once; a queue reference does not authorize another copy. |
| [Observations](../../observations/service/src/store/start.rs) | Installation history, source generations, series, ordered measurements and, in schema 2, exact dryer assignments and paired inputs. The captured view must match the admitted history. No managed archives exist in this schema; #620 adds their committed references. |

Use `Config` (also exposed as `HostImage`) to declare the private staging
directory, namespace and non-secret prerequisites. Machines and Projects use
their established publication namespaces. Pass their verified Storage lineage
or `None` only for an unbound owner. A legacy Projects location in use or
working copy requires an external data identity. Deployment must map all
external data and keys and arrange their independent preservation: an image
does **not** contain unsaved files in an editable directory.

### Image version 1

- **SQLite:** a file-backed database, copied by the online backup API in a
  read transaction. Inspect the resulting file read-only with the owner's
  collations. Preserve the whole file, not a table-by-table reconstruction.
- **PostgreSQL:** a logical JSON Lines export. Each record is `[name, row]`
  using PostgreSQL's native JSON conversion. Apply the matching schema first;
  use its types and constraints, not inferred JSON types or line order. Empty
  tables have no rows. Sequence records follow table rows and contain
  `last_value` and `is_called`; preserve both, even for unused or skipped
  allocations. The deployment freeze must also exclude `nextval` and
  `setval`, which are not protected by repeatable read alone. This is not
  `pg_dump` format.
- Both engines check the exact SQLx history and table set. Update the owner's
  declaration with each migration adding or dropping a relation. PostgreSQL
  exports only declared relations in `public`. Unknown schema or unresolved
  inventory means failed capture, never an empty replacement.
- Size the private filesystem for staged images plus scratch space. The Host
  image limit remains 64 MiB; other images allow up to 64 GiB each. Sealing
  temporarily requires both the partial and final image. An admitted reader
  owns a verified anonymous copy until dropped. The private envelope and
  partial files are not backup artifacts. Explicit release also removes
  partial work after failure.

### Evidence for release integration

Observations registers with `participant_in_history`. After grant verification,
capture, image reads and release reject a key from another installation
(`Missing`) or timeline (`Diverged`) before touching staging. Capture also
verifies the identity in the exported database. These checks do not replace
the coordinator's independent deployment guard.

`cargo test --locked -p prism3d-observations --test snapshots` exercises this
participant on both engines. It reopens the SQLite backup and loads the
PostgreSQL records into an isolated matching schema, verifies measurement
and paired dryer replay at the same cut, refuses both copies under a rotated
timeline and tests cleanup after an interrupted handoff. This is not a
deployed restore tool or a replacement for the installed archive and
recovery drill.

Run `MACHINES_TEST_ENGINE=sqlite cargo test --locked -p prism3d --test installation_snapshots`
and repeat with `MACHINES_TEST_ENGINE=postgres`. The [Workshop test](../../crates/prism3d/tests/installation_snapshots.rs)
swaps the two groups of real owners, commits later writes, rebinds the ports
and checks every copied image and the archived bytes. Only Observations uses
a test schema. The test supervisor models independent generations, authority
and recovery decisions. Tests also remove the original pin records and
interrupt quota credit in disposable catalogs on both engines.
`cargo test --locked -p prism3d-snapshots` also changes the live
database during each engine's inventory read. The release still needs real
deployment custody, a complete writer fence and the real Observations
participant. Neither the test registration nor a successful package restart
authorizes advertising a ready snapshot.

## Related contracts

- [Host owner database](../../host/service/migrations/README.md#recovery-handoff)
  identifies Host's image, owner schema, key dependencies and where #622 and
  #544 must establish the coordinated cut and reconcile divergent histories.
  Being able to reopen either Host engine does not prove a coordinated backup.
- [Storage objects v1](storage-objects-v1.md#snapshot-pins) supplies `OwnerId`, immutable `ObjectRef` (ID, size, SHA-256), and `LocationId`. The [Storage snapshot port](../../storage/service/README.md#installation-snapshot-pins) protects the exact physical versions selected under the capture fence and verifies them on reopen. A live-reference release stops ordinary reads but does not release pins. A Storage receipt is not a ready installation manifest. Host must still establish the common cut, coordinate owner images, supply independent custody and revalidate the complete inventory before allowing a copy.
- [Observations measurements v1](observations-measurements-v1.md) grants resource/binding-scoped history and detector replay. Those ports neither confer installation-wide history access nor enumerate archived bytes. They need no widening for snapshots: the Observations owner exports its database and supplies the exact Storage references of committed archives in that view, when archives are implemented. No available graph bucket, replay cursor or session key reconstructs an owner image. Capture-disabled or incomplete measurement coverage stored in the image remains what it was; snapshot completeness is not a promise of complete monitoring coverage. [#613](https://github.com/prism3d-app/prism3d/issues/613) owns the Observations store and its adapters.
- `cargo test --locked -p prism3d-contracts` pins v1 Rust shapes and tests scope, exact inventories and state decisions. It does not establish any backend or deployment property. Before wiring callers, [#622](https://github.com/prism3d-app/prism3d/issues/622) should exercise a coordinated cut with concurrent writes against disposable SQLite/Postgres owners; interrupted and failed exports; live-reference release followed by tiering and source cleanup while a snapshot is pinned; restart before copy or partway through release; duplicate release with an open reader and other pins; missing or corrupted versions; and an older owner or Storage restore with incomplete evidence. Check that exact copied bytes still match, readers stay protected and live data is never removed by snapshot release. [#544](https://github.com/prism3d-app/prism3d/issues/544) owns package-level external recovery with dependencies and keys.

The [in-process compatibility rule](module-contracts.md#version-and-authority) applies to shape and meaning: incompatible Rust fields, variants, signatures or semantics need a new version. This slice does not choose a serialized package format, an HTTP adapter or a package CLI.
