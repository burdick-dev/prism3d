# Keep projects in a per-person app whose files carry their origin

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-15

## Context and Problem Statement

[ADR 0010](0010-running-services.md) names Projects as a profile that owns the model-site connectors, and [ADR 0009](0009-sliced-file-event.md) stores one sliced file. Neither says what a model is, how a CAD file, a 3MF and a sliced file relate, who may change them, or how the app runs without Prism3D. The path from idea to print (find or design, slice, print) needs those answers before the slicer (#32), CAD (#34), the print workflow (#31) and the project and import (#33) can be built.

## Decision Drivers

- Every file must show where it came from, so attribution survives an edit.
- The CAD file, its mesh, its 3MF and its sliced file are the same thing at different stages.
- The app is per person. People share projects with each other, and a project belongs to its members, with no owner.
- Like the filament app ([ADR 0022](0022-filament-product.md)), it runs bundled with Prism3D or on its own, from one repository.
- A browser holds no storage credentials ([ADR 0009](0009-sliced-file-event.md)).
- A person who runs it on their own should not need to learn object storage first.

## Considered Options

- A `project-service` program with immutable file revisions, each with an origin, behind the same proxy pattern as the filament service
- Files with a role tag in a flat list
- Models in a shared library that projects reference
- Part of the `prism3d` program

## Decision Outcome

Chosen option: "A `project-service` program with immutable file revisions, each with an origin", because attribution and the relation between representations are stored data, not a naming convention.

**The program and the products:**
- A `project-service` crate owns projects, models, file revisions, locks and the connectors. It is the only writer of their tables, and it is the service that accepts an upload and stores the object (#15). It is not a file manager and not a second file-service process.
- It follows [ADR 0015](0015-filament-service-process.md) and [ADR 0022](0022-filament-product.md): its own migration history, its own build served at `/projects`, and, when bundled, the proxy routes `/projects` and `/api/projects/` to it with the session check of ADR 0015, and sign-in from the shared sign-in library when on its own.
- Without a printer service it finds no printers and nothing fails. Printing is a feature that appears when Prism3D is present.

**The shape of the data:**
- A **project** belongs to its **members** and holds models. It holds nothing else. There is no owner and no manager role. Each member has `read` or `write`. Write covers everything to do with files: import, slice, print, edit and branch.
- Arrangement and material live in the print and sliced revisions, not in the project. Arranging parts on a plate changes the slice, so it is saved as a new revision of the 3MF. When the printer side records a print, it records it against the sliced revision's id (an id, with no foreign key between the programs' tables). The project page shows that history read-only, for example "this plate was printed 3 times, last on the H3C". The printer service owns the count and the project service only displays it. Without a printer service there is no history and nothing fails.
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
- Conversion may run in the browser or on the server as a job inside `project-service` (a Postgres job row, no broker). The derived revision records the tool and settings, not where it ran.

**Size:**
- The history is not git's tree. Nothing merges back, and a new line can start from any revision, including one in another project or one shared by someone else, through a derived-from link. Each revision still has one parent.
- A 3MF is stored as its parts: each mesh, thumbnail and settings file is its own content-hashed blob, and the zip is assembled on download. A 3MF's identity is a manifest listing each part's path in the package and its hash, and the manifest is itself hashed. A re-arranged branch then costs only the changed parts.
- A sliced revision is a cache. Its record (settings, slicer version, branch position) stays. Its bytes may be dropped after a while unless the revision was printed or pinned. Bytes a pending print request or a live print job needs are kept until the job ends and the printer side's recorded-print event has been applied, so a revision cannot be dropped between pressing Print and the record. For a 3MF stored as parts, the service assembles the archive from the manifest when the printer service asks for it. A revision is printed when the printer side records a print of it, and the printer service's setting decides when that is: when the printer accepts the job, when filament first flows, or when the job finishes. The printer side then emits an event carrying the revision's id, and the project service keeps that revision. A job cancelled before it is recorded leaves an ordinary sliced revision. Standalone, with no printer side, a person pins a revision by hand. Printed revisions are always kept, as the record of what was printed. Choosing a dropped revision to print re-slices it first, with the recorded slicer version. Every sliced revision records the slicer version. A re-slice is a new revision on the same branch. It does not replace a dropped one, which stays as a record.
- Deleting a branch removes a blob only when no revision points at it. A branch cannot be deleted while another revision, in any project, is derived from it. The app lists the dependents and offers to detach them: the dependent keeps its record and its origin, but loses the link. Deleting a project removes its revisions, and a blob only when no revision in any project uses it. It keeps what a printer used to print, and bytes a pending request or live job still needs until the event has been applied. Print history is immutable, so a printed revision and the parts it needs are kept as print history outside any project, and so is a revision that another project derives from.
- The app shows storage used per project and per branch.

**Storage:**
- Blobs are stored through the S3 API. Their object keys come from the content hash. The service uses presigned requests for browser transfers where it can, and the browser holds no credentials.
- RustFS is the recommended deployment ([ADR 0010](0010-running-services.md)). Any S3-compatible store works.
- Compose has an optional `rustfs` profile that runs a bucket with the app for people without an S3 of their own. Helm has the same switch.
- There is no disk backend.

**The sliced-file event:**
- Saving a sliced revision commits no event. Pressing Print on a chosen revision and printer commits a print request with the event from [ADR 0009](0009-sliced-file-event.md). It carries the revision and its object key, which for a 3MF is the manifest's key. Slicing never starts a print.

### Consequences

- Good, because attribution and "which 3MF came from which STEP" are queryable.
- Good, because sharing needs no copying, and history shows who saved what.
- Good, because the app runs without Prism3D and without printers.
- Bad, because every tool that saves a file, such as CAD or the slicer, must say what it was derived from.
- Bad, because a dropped sliced file costs a re-slice and may not reproduce exactly under a newer slicer.
- Bad, because someone who has accepted an invite cannot be removed by anyone else.
- Bad, because a lock and a draft are new things to build and explain.
- Bad, because the storage layer has one backend, so a bare Postgres-and-a-folder install is not possible.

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
- A test shows that a dropped sliced revision is re-sliced before printing.
- A test shows that deleting a branch keeps a blob another revision uses.
- A test shows that a branch with a dependent revision cannot be deleted until the dependent is detached.
- A test shows that a sliced revision does not start a print.
- The product starts and passes its tests with no printer service and none of `prism3d`'s tables, as [ADR 0022](0022-filament-product.md) requires of filament.
- Review rejects an owner or manager role, a browser holding storage credentials, a disk storage backend, a file saved without an origin, a copy made by sharing, a second writer of these tables, a 3MF stored only as one opaque zip, and a plan, run counter or print count stored by the project service.

## Pros and Cons of the Options

### A `project-service` program with immutable file revisions, each with an origin

- Good, because provenance and lineage are data.
- Bad, because every producer has to supply them.

### Files with a role tag in a flat list

- Good, because it is the simplest.
- Bad, because the app cannot tell that a 3MF came from a STEP, and attribution is left to file names.

### Models in a shared library that projects reference

- Good, because one improvement reaches every project.
- Bad, because it grows into the file manager that #15 and #33 rule out, and deleting a model needs a rule for every project that uses it.

### Part of the `prism3d` program

- Good, because it is the least work now.
- Bad, because it contradicts [ADR 0010](0010-running-services.md) and cannot run on its own.

## More Information

- [ADR 0024](0024-model-connectors.md) records how models come in from model sites.
- [ADR 0010](0010-running-services.md) says "Object storage is RustFS". Read it as the recommended store, per this record.
- #15 becomes the blob store and revisions in this service. #33 is the project and the import. #32 and #34 save revisions through its API.
- A 3MF stored as parts saves space only if the slicer rewrites unchanged mesh parts byte for byte. Check this against real MakerWorld and Printables files before relying on it.
- #31 builds the print start on this rule: choosing a revision and pressing Print.
- Look at this again when someone asks for a disk backend.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
