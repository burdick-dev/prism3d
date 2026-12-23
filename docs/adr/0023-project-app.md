# Keep projects in a per-person app whose files carry their origin

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-15

## Context and Problem Statement

[ADR 0010](0010-running-services.md) names Projects as the service that owns the model-site connectors, and [ADR 0009](0009-sliced-file-event.md) stores one sliced file. Neither says what a model is, how a CAD file, a 3MF and a sliced file relate, who may change them, or how the app runs without Prism3D. The path from idea to print (find or design, slice, print) needs those answers before the slicer (#32), CAD (#34), the print workflow (#31) and the project and import (#33) can be built.

## Decision Drivers

- Every file must show where it came from, so attribution survives an edit.
- The CAD file, its mesh, its 3MF and its sliced file are the same thing at different stages.
- The app is per person. People share projects with each other, and a project belongs to its members, with no owner.
- Like the filament app ([ADR 0022](0022-filament-product.md)), it runs bundled with Prism3D or on its own, from one repository.
- A browser holds no storage credentials ([ADR 0009](0009-sliced-file-event.md)).
- Desktop slicers and CAD programs must be able to open and save these files, including through their own Open dialog, without losing a revision.
- A person who runs it on their own should not need to learn object storage first.

## Considered Options

- A Projects module with immutable file revisions, each with an origin
- Files with a role tag in a flat list
- Models in a shared library that projects reference
- Store projects inside the printer service

## Decision Outcome

Chosen option: "A Projects module with immutable file revisions, each with an origin", because attribution and the relation between representations are stored data, not a naming convention.

**The module and the products:**
- The `project-service` is the Projects app's service ([ADR 0010](0010-running-services.md)). Projects is files bundled into projects across their life, from CAD source to sliced file, with discovery and import. Plate preparation, the slicer and CAD belong to Production, not to this service ([#568](https://github.com/burdick-dev/prism3d/issues/568)).
- A `project-service` crate owns projects, models, file revisions, locks and the connectors. It is the only writer of their tables, and it is the service that accepts an upload and stores the object (#15). It is the file service: there is no second one. It does what a person needs to acquire and keep a model and its files, which overlaps with what a self-hosted model library such as Manyfold offers, so a person has no reason to run both.
- Like [Filament](0015-filament-service-process.md), Projects builds independently and owns its migrations. Register it in the standalone Projects executable and the full bundle. Preserve the profile check on `/library`, `/workspace`, existing `/projects` links, `/projects/assets/` and `/api/projects/` when the host serves the [shell document](0008-frontend-composition.md#two-destinations-in-the-projects-frontend). The host supplies trusted sign-in in every release.
- **Projects by Prism3D** is the release with the host, the Projects app and the Settings app. It includes file storage and access checks, not a printer service, Filament or Production. Plate preparation, slicing, CAD and printing appear with Production, which only the full Prism3D includes. The [distribution](0006-helm-and-compose.md#product-and-distribution-are-separate-choices) supplies the trusted host, including [ingress identity](0004-oidc-sign-in.md#home-assistant-apps) in a Home Assistant App. An installation Admin still has no implicit right to another person's files.

**The shape of the data:**
- A **project** belongs to its **members** and holds models. It holds nothing else. There is no owner and no manager role. Each member has `read` or `write`. Write covers importing, editing, branching, slicing and offering that project's exact revision for production. It does not authorise operating a printer: submitting and dispatch also need workshop permissions ([Workshop permissions and project access](#workshop-permissions-and-project-access)).
- Arrangement and material live in the print and sliced revisions, not in the project. Arranging parts on a plate changes the slice, so it is saved as a new revision of the 3MF. When a job finishes, the printer side records it against the sliced revision's id (an id, with no foreign key between the programs' tables). The project page shows that history read-only, for example "this plate was printed 3 times, last on the H3C". The printer service owns the count and the project service only displays it. Without a printer service there is no history and nothing fails.
- A **model** belongs to one project. A duplicate, into the same or another project, is a new model whose origin names the one it came from.
- A **file** belongs to a model and has a **kind**: `source` (CAD), `exchange` (STEP), `mesh` (STL, OBJ), `print` (3MF with plates and settings), or `sliced` (G-code or a sliced 3MF).
- A file is a chain of **revisions**. A revision points at an immutable **blob** stored once by content hash. It records the profile that saved it, the time, its parent revision, and, for a derived file, every revision it was derived from, each with the tool and settings. A plate with parts from two models names both.
- Every revision has an **origin**: an imported source (its URL, author, license, and the connector), a parent in this app, or "created here". A revision cannot be stored without one. A file altered from a download keeps the chain back to the download.

**Sharing and editing:**
- Sharing adds a member. There is no copy. Members work on the same files.
- Any writer may invite a person who has a profile. An invite is pending until the invited person accepts, and grants nothing until then. The inviter can cancel it before then.
- A member can remove only themself. The project is deleted when its last member leaves. A member who leaves keeps their name on the revisions they saved, and the files stay with the project.
- One editing session holds a file's lock at a time. Another member sees the file read-only, with the holder's name, and can still view and download the latest saved revision, and a writer can still slice it. The lock is per file and per session, and an idle timeout releases it. Unsaved work becomes a draft revision.
- No takeover. Live editing together is not built.
- Branches are part of the model from the start. A revision has one parent. Saving from a revision that already has a child starts a new branch, and nothing is merged automatically. A branch is a line of revisions, and re-slicing stays on its branch as a new revision. A sliced file is printed by choosing a revision. There is no "out of date" state.

**The two workflows:**
- Print path: a downloaded 3MF is sliced and printed, usually as it is. Re-arranging it forks a new branch from that revision, and the old branch is untouched.
- Alter path: export a mesh from the 3MF, edit it in CAD, and make a new 3MF on a new branch.
- A mesh is exported from a 3MF only on request, choosing plate and objects. The choice is recorded on the revision.
- Conversion may run in the browser or on the server as a job inside `project-service` (a job row in Projects' database, no broker). The derived revision records the tool and settings, not where it ran.

**Size:**
- The history is not git's tree. Nothing merges back, and a new line can start from any revision, including one in another project or one shared by someone else, through a derived-from link. Each revision still has one parent.
- A 3MF is stored as its parts: each mesh, thumbnail and settings file is its own content-hashed blob, and the zip is assembled on download. A 3MF's identity is a manifest listing each part's path in the package and its hash, and the manifest is itself hashed. A re-arranged branch then costs only the changed parts.
- A sliced revision's record (settings, slicer version where known, branch position) stays. Queued, active and uncertain starts are protected until reconciled. Sending is not recording a print, and a print-recorded event protects the exact revision or artifact. Only a reproducible, unprotected slice can become a cache candidate, and until the reference audit and an explicit discard policy exist, committed bytes are kept ([Standalone artifacts and print retention](#standalone-artifacts-and-print-retention), [Resolve revision policy in Projects](#resolve-revision-policy-in-projects)). An externally sliced file's settings and slicer version stay unknown. A re-slice is a new revision on the same branch.
- Deleting a branch removes a blob only when no revision points at it. A branch cannot be deleted while another revision, in any project, is derived from it. The app lists the dependents and offers to detach them: the dependent keeps its record and its origin, but loses the link. A deleted project's revisions that others derive from are kept.
- The app shows storage used per project and per branch.

**Storage:**
- Blobs are stored by content hash at a named storage location: an S3-compatible bucket or a managed filesystem root ([Multiple storage locations](#multiple-storage-locations)). Their keys come from the content hash in both.
- The service uses presigned requests for browser transfers where it can. The browser holds no storage credentials and has no filesystem access to the server.
- Today Compose provisions a private RustFS bucket. The [Storage module](0029-managed-storage.md) provides a managed local directory by default for new installations and supports optional S3-compatible locations.

**Desktop programs:**

Decided:
- Projects keeps the content-addressed store, immutable revisions, the origin of every revision, and edit locks. Nothing Projects has accepted is later replaced, and there are two paths. A file accepted into a project's history is kept as an immutable revision of that file. A [standalone artifact](#standalone-artifacts-and-print-retention) is kept as immutable bytes that belong to the submitting profile, with no project and no revision. This does not promise that every save a desktop program makes outside Projects is captured.
- Desktop slicers and CAD programs get native access to Projects' files: they open a file the way they open any other, including through their own Open dialog.
- Projects offers **Open in slicer** and **Open in CAD** links ([#570](https://github.com/burdick-dev/prism3d/issues/570)).
- An optional folder that desktop programs open comes first, on a local path or a NAS share ([#571](https://github.com/burdick-dev/prism3d/issues/571)). Cloud storage as a target comes later.
- Plate preparation, the slicer and CAD in the browser belong to Production. They take files from Projects and return results to it in the same way.

Not decided, and not to be built on until it is:
- Whether, when and how a save made outside Projects is noticed and accepted, and so which outside saves become revisions.
- Where the folder adapter runs, and whether it is part of Projects or a client of its API.
- How a file gets into the folder and is kept up to date there, and whether the folder holds only current files or some history.
- How a save in the folder is captured: when it is noticed, what its parent is, and what happens to the file it overwrote in the folder.
- What happens when a save in the folder meets a newer revision in Projects.
- Whether an edit lock is taken, shown or enforced for a desktop program.
- How a result returns from an Open link, and how it is tied to the revision that was opened.

[#570](https://github.com/burdick-dev/prism3d/issues/570) and [#571](https://github.com/burdick-dev/prism3d/issues/571) propose answers to several of these. They are proposals until confirmed, and this record does not adopt them.

**Three things that hold files:**
- The **content-addressed store** is authoritative. It lives at named storage locations, which are S3-compatible buckets or managed filesystem roots, including mounted storage ([Multiple storage locations](#multiple-storage-locations)). A managed filesystem root is a supported backend, so Projects does write to a filesystem, and to a share when a root is mounted from one.
- **Native working directories** are already built. Projects publishes editable files and a manifest under `Projects/` at a project's storage location, and a writer reviews external edits before they become revisions ([Native working directories](#native-working-directories), [Review external edits](#review-external-edits-against-the-published-baseline)). A revision policy can also let an active writer's browser request automatic capture of a settled in-place edit, which the service rechecks before accepting ([Resolve revision policy in Projects](#resolve-revision-policy-in-projects)). That existing policy covers working directories only. How the proposed folder captures a save is separate and unresolved.
- The **folder for desktop programs** above is proposed and not built.

Whether working directories and the proposed folder are one thing, or two that coexist, is not decided. Neither replaces the content-addressed store.

**The sliced-file event:**
- Saving a sliced revision commits no print event. Projects stores the selected input and resolves its storage reference. Production owns the submission and the confirmed dispatch instruction, and the printer service alone dispatches ([ADR 0009](0009-sliced-file-event.md#dispatch-requires-confirmation)). Slicing never starts a print: a person starts one by choosing a revision and confirming.

### Consequences

- Good, because attribution and "which 3MF came from which STEP" are queryable.
- Good, because sharing needs no copying, and history shows who saved what.
- Good, because the app runs without Prism3D and without printers.
- Good, because a desktop program can open a file natively, and nothing Projects has accepted is overwritten.
- Bad, because how a desktop save becomes a revision is still open, so the folder cannot be built yet.
- Bad, because every tool that saves a file, such as CAD or the slicer, must say what it was derived from.
- Bad, because a dropped sliced file costs a re-slice and may not reproduce exactly under a newer slicer.
- Bad, because someone who has accepted an invite cannot be removed by anyone else.
- Bad, because a lock and a draft are new things to build and explain.

### Confirmation

- A test shows a revision with no origin refused.
- A test shows that a pending invite grants nothing and can be cancelled.
- A test shows that a member can remove only themself.
- A test shows that the project is deleted with its last member.
- A test shows that a leaver's revisions keep their name.
- A test shows a second session refused the lock, and the first session's save kept.
- A test imports a file, alters it, and finds the original URL through the revisions.
- A test shows that saving from a revision that already has a child creates a branch and keeps both.
- A test shows that a conversion records its plate and object choice.
- A test shows that a printed or pinned sliced revision keeps its bytes, and so does one whose job was sent and has not finished.
- A test shows a revision derived from two revisions naming both.
- Once dropping bytes is allowed, a test shows that a dropped sliced revision is re-sliced before printing.
- A test shows that deleting a branch keeps a blob another revision uses.
- A test shows that a branch with a dependent revision cannot be deleted until the dependent is detached.
- A test shows that a sliced revision does not start a print.
- The product starts and passes its tests with no printer service and none of `prism3d`'s tables, as [ADR 0022](0022-filament-product.md) requires of filament.
- A test shows that a file accepted into a project's history, from any source, adds a revision and leaves every earlier revision's bytes in place.
- A test shows that a staged standalone artifact keeps its exact bytes and creates no project and no revision.
- Review rejects an owner or manager role, a browser holding storage credentials, a store that is not content-addressed, a file saved without an origin, a copy made by sharing, a second writer of these tables, a 3MF stored only as one opaque zip, and a plan, run counter or print count stored by the project service. Review also rejects plate preparation, slicer or CAD code in the project service, plain named files in place of the content-addressed store, a network drive served by Projects, a file accepted into a project's history that replaces stored bytes instead of adding a revision, and a standalone artifact whose bytes change after staging.

## Pros and Cons of the Options

### A Projects module with immutable file revisions, each with an origin

- Good, because provenance and lineage are data.
- Bad, because every producer has to supply them.

### Files with a role tag in a flat list

- Good, because it is the simplest.
- Bad, because the app cannot tell that a 3MF came from a STEP, and attribution is left to file names.

### Models in a shared library that projects reference

- Good, because one improvement reaches every project.
- Bad, because a model shared by several projects needs a rule for every project that uses it when it is deleted, and it is a library whose scope the workflow does not set.

### Store projects inside the printer service

- Good, because it is the least work now.
- Bad, because it contradicts [ADR 0010](0010-running-services.md) and cannot run on its own.

## Options considered for desktop access

These are the ways a desktop program's Open dialog could reach Projects' files. A folder beside the content-addressed store was chosen as the direction. Its behaviour is still open, as the decision above says.

### A folder that desktop programs open, beside the content-addressed store

- Good, because any program opens and saves plain files, while Projects keeps the store, the revisions and their origin.
- Bad, because files are held in two places, and how a save in the folder becomes a revision has to be designed.

### Plain-file storage in place of the content-addressed store

- Good, because there is nothing to keep in step: the files a program opens are the files Projects keeps.
- Bad, because a save overwrites the bytes it replaces, so an earlier revision, its origin and a printed file cannot be guaranteed to survive.
- Bad, because identity would come from paths and names, which this record rejects as evidence of origin or ancestry.

### A network drive served by Projects

- Good, because a program opens the files with no second copy.
- Bad, because Projects would run a file-sharing protocol as a second way in, with its own sign-in beside the proxy and the session ([ADR 0015](0015-filament-service-process.md)).
- Bad, because a save arrives as an overwrite, with no statement of which revision it came from.

### A tracking-only index of files kept elsewhere

- Good, because people keep their own folders, and nothing is copied.
- Bad, because Projects would not hold the bytes, so it could not keep a revision that a program overwrites, or one that someone moves or deletes.
- Bad, because a record of what was printed would point at a file that may have changed.

## More Information

- [ADR 0024](0024-model-connectors.md) records how models come in from model sites.
- #15 becomes the blob store and revisions in this service. #33 is the project and the import. #32 and #34 save revisions through its API.
- A 3MF stored as parts saves space only if the slicer rewrites unchanged mesh parts byte for byte. Check this against real MakerWorld and Printables files before relying on it.
- #31 builds the print start on this rule: choosing a revision and confirming.
- Look at this again when the open points under Desktop programs are confirmed.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

> Compose has an optional `rustfs` profile that runs a bucket with the app for people without an S3 of their own. Helm has the same switch.

~~Compose has an optional `rustfs` profile that runs a bucket with the app for people without an S3 of their own. Helm has the same switch.~~

The current Compose workshop provisions a private RustFS bucket using credentials generated once and persisted locally. The [local default for new installations](0006-helm-and-compose.md#databases-in-every-package) does not redirect an existing Library.

The workshop uses one bucket for all its profiles. Settings can select an existing bucket before the first import. After a revision is committed, Settings can rotate the credentials for that same destination, but cannot change the destination or fall back to another bucket. Changing a Library's bucket requires an explicit migration; opening an existing Library against a different bucket is not a migration. A storage change and a concurrent import must not publish a revision pointing at the previous bucket.

### Multiple storage locations

> Blobs are stored through the S3 API.
>
> There is no disk backend.
>
> The workshop uses one bucket for all its profiles. Settings can select an existing bucket before the first import. After a revision is committed, Settings can rotate the credentials for that same destination, but cannot change the destination or fall back to another bucket. Changing a Library's bucket requires an explicit migration; opening an existing Library against a different bucket is not a migration. A storage change and a concurrent import must not publish a revision pointing at the previous bucket.

~~Blobs are stored through the S3 API.~~

~~There is no disk backend.~~

~~The workshop uses one bucket for all its profiles. Settings can select an existing bucket before the first import. After a revision is committed, Settings can rotate the credentials for that same destination, but cannot change the destination or fall back to another bucket. Changing a Library's bucket requires an explicit migration; opening an existing Library against a different bucket is not a migration. A storage change and a concurrent import must not publish a revision pointing at the previous bucket.~~

[Storage](0029-managed-storage.md#locations-and-access) registers and verifies named locations. Projects selects one default for new projects and owns each project's binding, content hashes, immutable revisions, permissions and retention rules. It uses the Storage contract for bytes on both filesystem and S3 backends. The browser works through Projects and never needs storage credentials or filesystem access to the server. A managed root is not an Inbox for incoming files.

Each project has a stable location ID, not a reference to whichever destination is currently the default. [#617](https://github.com/burdick-dev/prism3d/issues/617) starts with fresh installations, not importing pre-Milestone 1 databases or adopting preexisting roots or buckets. For a supported future upgrade, preserve the existing destination and project binding without copying or rewriting their data. Never assume an external Library lives in a bundled bucket. A location change cannot retarget an in-use ID. Renaming a location or replacing its credentials keeps its identity.

An import binds to the displayed location. Recheck it when committing, including when settings change during the transfer. Reject a removed or replaced destination rather than redirecting the upload. Existing revisions, covers and downloads resolve through the project's binding, even when another location becomes the default.

**Move project** copies all retained data to the selected location and verifies the manifests and part hashes. Changes to the project during the copy must be included or prevent the switch. Commit the binding change atomically, preserving IDs, history, attribution and membership. Keep the source authoritative until then. Cleanup must not remove a blob another revision, reader or pending operation still needs at that location. A failed copy or interrupted verification leaves the original available and the move retryable.

Verify with disposable fresh S3 and filesystem locations: change the default during an import, move a project in both directions, and interrupt a move before switching. Check that shared parts remain readable at the source and that the same project and revision IDs still download correctly after a successful move.

### Exact original 3MF downloads

> A 3MF is stored as its parts: each mesh, thumbnail and settings file is its own content-hashed blob, and the zip is assembled on download.

~~A 3MF is stored as its parts: each mesh, thumbnail and settings file is its own content-hashed blob, and the zip is assembled on download.~~

Keep the part manifest for a revision and rebuild its ZIP on **Download 3MF**. In addition, for a new import, keep the exact incoming archive as one immutable blob in the same location. Its key hashes the complete input bytes, not the part manifest. **Download original** verifies the archive's size and SHA-256 before returning it under its imported filename. A rebuild can preserve the parts but lose ZIP metadata; it is never a substitute for the original.

The importing revision records the original alongside its provenance. Reusing the same bytes does not share membership, attribution or filenames. An identical archive costs no additional blob at the same location; a different ZIP with identical parts costs one additional archive. Protect originals from automatic revision cleanup. Copy and verify them on moves. Older imports without an original remain rebuildable, not retroactively exact.

### Project files and revision history

> A **project** belongs to its **members** and holds models. It holds nothing else.
>
> A **file** belongs to a model and has a **kind**: `source` (CAD), `exchange` (STEP), `mesh` (STL, OBJ), `print` (3MF with plates and settings), or `sliced` (G-code or a sliced 3MF).

~~A **project** belongs to its **members** and holds models. It holds nothing else.~~

~~A **file** belongs to a model and has a **kind**: `source` (CAD), `exchange` (STEP), `mesh` (STL, OBJ), `print` (3MF with plates and settings), or `sliced` (G-code or a sliced 3MF).~~

A project belongs to its members and holds models and files. Files belong directly to one project; a file may additionally belong to a model in that project. This lets a person add design files before organizing models and keep project-wide instructions or reference material without inventing a model. In addition to the five design and fabrication kinds, recognize `document`, `image` and `other`. Unknown formats are opaque attachments.

A file ID identifies the logical file. A revision ID identifies one save, including its filename at that time. Content hashes identify bytes, not files or ancestry. A local upload can start a history without claiming a community origin. Subsequent saves explicitly name one parent on the same file. Two saves from one parent start separate lines of work, even when the names match. A different representation is a separate file, not an edit. Adding a file does not claim how it was derived.

### Model membership and revision inputs

Model names are unique within a project, ignoring case. A writer may group a file's whole history under a model, rename the model, or leave the file at project level. Membership is current organization, not a historical claim. Moving a file between groups does not change its revision IDs, attribution or downloads.

Record the exact input revisions of a conversion or arrangement separately from the edit parent. A single operation can use inputs from multiple models, with optional tool and settings shared by that operation. An uploaded file may have no known inputs. A writer can record them at save time or once afterward, without rewriting the save. To use different inputs, save a new revision. Do not assume the parent's inputs were used again.

These links stay inside one project. A same-file edit belongs in the parent tree, not the input list. Reject cycles through either kind of link, including concurrent attempts to form a cycle. Saving, organizing or identifying an externally sliced file does not run a slicer or submit a print.

### Native working directories

Treat external CAD tools and slicers as first-class clients of the user's storage, not of the private blob layout. New projects automatically publish editable files and a versioned `project.json` under `Projects/` at their bound location. Do not relocate existing immutable blobs or duplicate the acquisition in an `Originals/` folder. Upgrade does not bulk-copy old Libraries. Writers can prepare an existing project explicitly or by saving a change.

Keep a model's design and exchange files and meshes together in `Models/<model>/`. Use `Plates/` for print files and `Sliced/` for sliced files. Only supporting folders are configurable. Create folders as needed. The manifest identifies files and models by ID, maps paths to exact revisions and hashes, and records parents and derivations. The latest save is the working selection, not a merge, a release or an instruction to update the recorded inputs of another file.

Projects' database and immutable storage remain authoritative. Publish native files first, then replace the service-owned manifest. Keep a generation and publication receipt to recover after interruption. A failed publication leaves the Library usable. Do not ingest a working manifest as instructions or infer ancestry from filenames. Create distinct names for new revisions rather than overwriting a possible external edit. Never delete former working copies automatically. This costs extra storage but preserves work until external edits can be reconciled.

### Review external edits against the published baseline

Treat scans as observations, not saves. Compare a bounded inventory of one verified working directory to the database receipt and its per-location path records. An S3 ETag is a conditional-read validator, never the content hash. Reject incomplete inventories and mismatched manifests rather than reporting mass deletions. Never follow symlinks or accept linked or special files.

A writer confirms one change after a fresh comparison. Store stable edits as immutable revisions of their exact base. Preserve edits to older copies as explicit branches. Add unknown files only by request. Record the reviewer separately from the unknown external author. Reuse normal 3MF validation, part storage and exact-byte downloads. Accepting an edit records the bytes already at its path without writing them back. A confirmed move changes only the working path. A restore creates a missing copy only after rechecking access and location, and never replaces a different file.

Reconcile only what can be observed. A scan cannot recover intermediate saves overwritten between scans. Automatic capture and retention policies are separate decisions.

### Resolve revision policy in Projects

Choose a complete rule for each existing file kind from the project, its current location, the workshop or the built-in defaults, in that order. Scope choices belong to the service, not browser storage or `project.json`. Reject stale settings and automatic saves after a policy or location change.

An active writer's browser can request automatic captures from a read-only scan. The service rechecks both eligibility and content before accepting one settled in-place edit. Use storage modification time only for quiet periods and server save time for checkpoint intervals. Neither determines identity. Record the triggering profile separately from a human reviewer. With no writer present there is no scheduled access to the workshop.

Compute retention and presentation over complete histories. Preview which revisions would be kept, protect originals, branch tips, pins and recorded inputs, and keep **all** bytes. Preview is not permission to evict. Dropping sliced bytes still requires reproducible slicing, protection for printed revisions and live jobs, and reference accounting for shared blobs.

### Name a saved project state

Capture the latest revision per file under the same project lock and generation check as other writers. Freeze model organization and the presence of derivations: an operation recorded later must not silently become part of an earlier snapshot. Retain the transitive closure of edit parents and recorded inputs, including historical versions of a file whose latest revision is also selected. Reference immutable revisions, not storage paths, working copies or duplicate blobs. A release is a one-way project-local designation, not a publication mechanism.

Restore into a new writer-private project at the current location rather than replacing tips or appending synthetic edits in the source. This preserves the exact file set without deleting newer additions, rewinding a collaborator's work or reusing the source's editable paths. Remap file, revision, model and input IDs together; the storage location can subsequently change independently for either project. A portable export includes historical dependencies separately from the selected working set.

### Personal work is not project membership

> A **project** belongs to its **members** and holds models. It holds nothing else.

Keep personal work outside the shared project. The `project-service` owns **My Designs** for each signed-in profile in both [bundled and standalone Projects](0008-frontend-composition.md#two-destinations-in-the-projects-frontend). Whether the list stays with Projects or moves to Production is not decided: the slicer, CAD and the queue were assigned to Production, and the private list was not. Until it is decided, its placement and access rules stay as written here. The list is not derived from Library membership, project recency or the workshop's production schedule.

Each work item has its own identity. It can start without a project or reference an accessible project, model, revision or snapshot by ID. Two experiments may refer to the same project, even to the same revision. Distinguish an intentional second item from a retry of the first save. Never copy files into the list or silently advance an exact reference to a newer save.

The profile owns the item's notes, stage, priority, preferences and resume point, and the manual order of its list. Priority does not determine position. Project membership grants no access to another person's items. Scope reads, edits and reordering to the authenticated profile, not a caller-supplied owner. Recheck Library access before returning linked details or resuming work. A reference is not an access grant. On revocation, withhold protected data and actions; switching profiles must not reveal the previous person's cached work.

Completing or removing an item changes neither the Library nor a production request. Saving a revision, releasing a snapshot or preparing a plate does not submit work. Submission is explicit, and production can accept an already sliced plate without a personal item. A finished print does not close a design.

### Library intake and per-revision attribution

> Every revision has an **origin**: an imported source (its URL, author, license, and the connector), a parent in this app, or "created here".

~~Every revision has an **origin**: an imported source (its URL, author, license, and the connector), a parent in this app, or "created here".~~

Record **how the save was obtained** separately from **what it changes**. An updated download can have both a new source record and an exact edit parent. A locally authored design needs no listing URL. A local upload of someone else's file does not make the uploader the author. A project, model, filename, extension or digest is not evidence of origin, ownership or permission.

For [#33](https://github.com/burdick-dev/prism3d/issues/33), one confirmed import writes to **one project at one storage location**. Review a group together, but give each file its own decision and each save its own attribution. Keep a single initial revision for Library presentation, not a project-wide license or a constraint that this file must be a 3MF. An alternate print profile is a separate file unless the person identifies it as an update to a specific save. Starting another project is a separate confirmation, not a partial success of the first one.

Keep the existing same-file parent and same-project input rules. Starting a new model or project from an accessible save creates a new file history. Record the exact source revision as provenance, not a cross-project edit parent or a live dependency on another project's storage. Preserve the credit of the source and its inputs. Following the origin back to the source still requires current access. Do not expose private project metadata through the link.

> Write covers everything to do with files: import, slice, print, edit and branch.

~~Write covers everything to do with files: import, slice, print, edit and branch.~~

Project access authorizes operations on Library data, not operation of a printer. Library is a personal design tool, not a publishing service. Preserve license text and links as optional metadata. Do not collect proof of rights, interpret the license or restrict file operations based on it. Keep existing private declarations out of copies and exports. Check membership, source and storage access independently of credit.

In [reviewed intake](../development/library-intake.md#transition-from-immediate-3mf-uploads), confirm the selection and storage destination before transferring files. Preserve existing projects, attribution and committed receipts.

Use the existing `project-service` storage, revision and membership boundaries in both deployments. Do not create a second file store, a project for a bookmark, or production work on import. See the [intake contract and verification cases](../development/library-intake.md) and [source handoff](0024-model-connectors.md#listing-links-are-not-download-requests).

### Standalone artifacts and print retention

> A sliced revision commits with the event from [ADR 0009](0009-sliced-file-event.md) in one transaction.

~~A sliced revision commits with the event from [ADR 0009](0009-sliced-file-event.md) in one transaction.~~

Saving a revision or [staging a standalone artifact](../development/README.md#stage-a-private-sliced-file-without-a-project) commits no print event. An artifact belongs to the submitting profile, not a placeholder project. Share immutable bytes by digest within a location, never identities, access or provenance. Keep the exact original alongside any package manifest. Attaching an artifact to a project requires a separate decision, source access, destination write access and preservation of the exact origin. [Dispatch requires confirmation](0009-sliced-file-event.md#dispatch-requires-confirmation).

> A revision whose job has been sent counts as printed from then on, whether or not the job finishes, so there is no gap between the send and the printer side's record.

~~A revision whose job has been sent counts as printed from then on, whether or not the job finishes, so there is no gap between the send and the printer side's record.~~

Protect queued, active and uncertain starts until reconciled. Sending is not recording a print, and recording is not accepting a successful plate. A print-recorded event protects the exact revision or artifact and its dependencies independently of project lifetime. Observation alone never stores a copy. Archiving an external file requires explicit per-job authorization and verified file identity and destination.

Unknown external settings and slicer versions stay unknown. Only reproducible, unprotected slices can be cache candidates. Before releasing bytes account for all references, including pins, snapshots, dependencies, shared parts, artifacts and print records. Reclaim only bytes that Projects itself recorded and nothing at that location still uses. Never remove an object just because it is unknown.

An unused standalone upload stays available for 30 days, and one its owner discards can be recovered for 7. Being pinned, attached to Library, needed by a print or part of a recorded print always overrides both. The periods are fixed, so no Admin setting is needed. A period ending removes access to the upload. An hourly check then deletes the bytes nothing else uses, along with what an unfinished upload left behind after 24 hours. See [upload retention](../development/README.md#upload-retention-and-recovery) and [removing unused files](../development/README.md#removing-unused-files).

### Workshop permissions and project access

> Project access authorizes operations on Library data, not operation of a printer.

~~Project access authorizes operations on Library data, not operation of a printer.~~

Projects checks project `read` or `write` membership and private artifact ownership. Prism3D independently checks [workshop permissions](0004-oidc-sign-in.md#separate-admission-identity-and-workshop-permissions). Neither check substitutes for the other. `write` permits editing, branching, slicing and offering that project's exact revision for production; submitting it also requires the workshop's submission capability. A standalone upload requires the submitting profile's own artifact instead. A project invitation never changes workshop privileges.

A Member can submit and [confirm dispatch](0009-sliced-file-event.md#dispatch-requires-confirmation) for their own eligible plate. No second person approves it. An Admin can coordinate shared work without joining the project. The service resolves the exact authorized input for that job, not a general download for the person starting it. If the submitter loses access before dispatch, hold the work until access is restored or a new authorized input is submitted. Do not release a live or uncertain job's storage protection. Neither an Admin role nor a shared queue entry grants access to source files, personal designs or private downloads. Standalone Projects retains its own access boundary without a workshop dependency.
