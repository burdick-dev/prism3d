# Project migrations

The project service applies these migrations before it listens, with history in
`_project_migrations`. Both bundled and standalone Projects use this same path
on a dedicated Postgres database. It does not require the printer or filament
migrations. See [Upgrade and restore](../../../../docs/guides/deployment.md#upgrade-and-restore)
if Projects was installed in the old shared workshop database.
`discover_settings` holds each profile's custom communities. `discover_credentials`
holds its encrypted hosted search keys. Neither stores queries or search results.

The Library migration adds projects, their profile memberships, imported models
and files, and the manifest for each immutable revision. Blob bytes live in
object storage, not Postgres. An import receipt makes retries idempotent per
profile. The storage settings migration stores the workshop-wide bucket
connection with encrypted credentials and takes the destination lock with the
first committed import.

The Library presentation migration adds optional display data derived from a
saved 3MF and, for imports started in Discover, the selected result's fallback
text and preview URL. It doesn't change any stored revision or its manifest.

Migration 5 replaces the singleton bucket with named locations. The settings
row keeps the edit revision and default location. Existing projects reference
their previous destination; no blob data moves during the upgrade. The
service reconciles the deployment fingerprint before it starts listening.
Filesystem locations store a root alias and marker UUID, never an unrestricted
path supplied by a browser.

Migration 6 adds optional original archive metadata to the importing revision.
It records the filename at import, byte length and SHA-256. The revision already
records the profile, time and source attribution. Older revisions keep their
manifests and have no original; there is no backfill from rebuilt packages.

Migration 7 gives every file a project ID and makes its model association
optional. Existing files keep their models. A composite foreign key keeps an
associated model in the same project. A revision can reference a parent only
on the same file. Save order is unique per file and independent of ancestry.
Existing revisions are numbered in save order without inventing parents.
Non-3MF uploads use an exact blob without a package manifest. The unique
profile/save ID is a retry receipt, not a new Library entry. Upgrade all
Projects instances together before saving additional files.

Migration 8 names existing models within each project, keeps their IDs and
memberships, and bases the Library view on the file's project rather than its
optional model. No input links are inferred. A derivation records one operation
on an output revision, with its ordered inputs in `project_revision_inputs`.
Composite foreign keys keep both ends in the same project. `save_model_id` and
`on_save` distinguish the original upload request from later organization and
input annotations when replaying a receipt. No stored bytes move. Upgrade all
Projects instances together; older writers cannot supply model names.

Migration 9 tracks each project's working generation, supporting folder names,
last successful publication and occupied working paths. Each path reservation
commits before the copy; the completed copy and manifest receipt are scoped to
the location revision. Existing projects start pending with default folders;
the migration writes no files or objects. Upgrade Projects instances together
so every writer advances the generation. Back up the database, immutable blobs
and working directories: the latter may contain unsaved external changes.

Migration 10 separates the reviewer of an external save from its unknown
author. Existing origin requirements still apply to imports and uploads.
Working paths are scoped to the storage location: a move must not change
the base revision of a copy left on another drive. Existing reservations
start at the project's current location. A file can prefer a confirmed
external path without changing an immutable revision or its download name.
Upgrade all Projects instances together before reviewing external changes.

Migration 11 stores overrides with workshop settings, storage locations and
projects. Existing scopes inherit manual capture, full retention and individual
history. Revisions start unpinned. Automatic captures record the triggering
writer separately from authors and reviewers. No working files or blobs change.

Migration 12 adds named project snapshots, frozen model names, references to
selected revisions and dependencies, and restore receipts. A nullable reference
to an immutable derivation distinguishes an unannotated save at capture time
from one annotated later. Existing projects start without snapshots. No files
are read or copied by the migration.

Migration 13 adds a personal Design Queue for each profile that adds work.
Existing Library projects do not populate it. A queue revision serializes
edits, and a creation receipt distinguishes retries from separate experiments.
Removal deletes the item and its personal content, leaving only the IDs and
request fingerprint for retry detection. Library links are bookmarks: the
view checks current membership and the exact target, without pinning a file
or requiring another service's tables.

Migration 14 allows an initial `own_design` revision with an exact original
and no listing or package manifest. The original 3MF listing requirements
remain unchanged. Snapshots can capture a missing URL. A local import receipt
binds its ID to a fingerprint of the selection; legacy receipts remain valid
without a fingerprint. No projects or files are rewritten.

Stop older Projects instances **before** starting any instance that applies
migration 14. SQLx checks `_project_migrations` at startup, even if no local
design has been saved yet. An older instance left running can fail to read a
member's entire Library once a project has no listing. Follow the
[upgrade and recovery procedure](../../../../docs/guides/projects-library.md#upgrading-to-local-designs)
instead of editing migration history or reinstating the old constraints.

Migration 15 adds private grouped import receipts. Each records the reviewed
intent digest, project and ordered entry results, including ZIP member paths
and bundle digests. It does not rewrite existing receipts, revisions or files.
Only new projects create a presentation anchor in `project_imports`. Upgrade
all writers together using the same backup and recovery procedure: old writers
cannot check grouped receipts when reusing an import ID.

Migration 16 adds immutable credit per revision and separate usage reviews.
It permits an `attributed_import` first revision without inventing authorship,
a listing or a package. Existing revisions retain their recorded fields,
cached embedded claims and save time. Acquisition method is `legacy` where
the original route wasn't recorded. No grant is backfilled. The migration
reads database records, not stored files or community sites.

Stop all old writers before applying it: they do not record credit.
Usage reviews are now retired. Current writers store only attribution and
do not consult or copy legacy reviews. No data migration is needed. Protect
the database and backups as private; they can still contain old evidence
references. Use the coordinated upgrade and recovery procedure above rather
than downgrading a binary or deleting review rows.

Migration 17 records the exact source of a `revision` origin separately from
edit parents and inputs. Existing revisions have no source pointer. Stop all
older instances before upgrading: their restore query omits the required
pointer when copying a snapshot that contains this origin. The transaction
fails without committing a restore receipt. Retry on a compatible instance
using the [upgrade procedure](../../../../docs/guides/projects-library.md#upgrading-to-local-designs).

Migration 18 records the last observed Discover connection health for each
saved provider. Previously saved providers start unchecked. Provider edits
invalidate in-flight observations, and the order of checks keeps a late
response from overwriting a newer result. No queries, results or keys are added
to the health record. Upgrade Project service instances together so all
provider edits perform verification and invalidate old health.

Migration 19 moves the existing Brave ciphertext, revision and health unchanged
to a row per profile and provider. No personal credential is needed for built-in
search. The retired provider's key is discarded, not recycled. Stop older writers
and back up the database and the deployment key separately before upgrading.
See [Discover setup](../../../../docs/guides/discover.md).

Migration 20 keeps community authorization separate from hosted search. Each
profile and service has at most one sealed access token and one pending
consent digest. Starting a replacement does not erase the current grant.
Disconnecting deletes both. Keep `PROJECT_COMMUNITY_KEY` separate from the
database backup. Restoring an old backup may restore previously disconnected
grants; revoke those authorizations at the provider as well.

Migration 21 adds private standalone artifacts and a view of location
references shared by projects and artifacts. The upload ID is a per-profile
retry receipt. Original bytes and 3MF parts use the existing managed store;
no projects, queue entries or jobs are backfilled. Upgrade all Projects
instances together: older writers do not check artifact references when
removing or rebinding locations. Back up both the database and the blobs.

Migration 22 accepts verified binary G-code as `bgcode`. Existing artifact
identities, receipts and stored bytes remain unchanged.

Migration 23 adds an optional, profile-checked artifact source to the root
of a local upload history. Only explicit attachments set this pointer; no
links are inferred from existing matching hashes. Upgrade all Projects
writers together so snapshot restores preserve the private source link.

Migration 24 adds private artifact pins and independent storage holds for
exact revisions and artifacts. Existing artifacts start unpinned. No job,
print record or hold is inferred from an upload. Upgrade Projects instances
together so all retention previews include holds. The migration does not
delete, copy or relocate bytes. Keep released rows for retry detection.

Migration 25 stores each profile's selected SearXNG engine names and a revision
in `discover_searxng`. No presets are backfilled, so a profile must choose an
engine before it can use built-in search. The revision keeps pagination bound
to the same selection. The table stores no queries, results, or credentials;
hosted providers and custom communities are unchanged.

Migration 26 adds an optional default search provider to `discover_settings`.
No preference is backfilled. A removed or disabled connection does not clear
the saved choice; the person can repair the connection, choose a different
default, or clear it. Credentials, engine selections and communities are
unchanged.

Migration 27 binds numbered production references to the inspected plate in
the package. Existing holds keep their state and a null plate number, even
on multi-plate packages. Stop older Projects writers before upgrading: they
cannot distinguish two plates on the same input when applying a transition.
No bytes move and no print, queue entry or new hold is inferred.

Migration 28 adds the discard time and the start of the unused period to
private uploads, and the `project_artifact_retention` view that derives
whether each one can still be used. Existing uploads get a full 30 days from
the upgrade. Stop older Projects writers first: they ignore a discard. No
rows or bytes are deleted.

Migration 29 adds `project_storage_cleanup`, the list of stored bytes to
check, and lets a private upload lose its location once it has expired and
been handed to cleanup. Such an upload always reads as removed. The migration
deletes nothing itself, but the service starts removing expired uploads'
unused bytes soon after it starts. Stop older Projects writers first: they
don't record unfinished uploads and can't read an upload without a location.
