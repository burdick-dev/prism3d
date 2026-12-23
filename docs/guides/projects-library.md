# Set up Projects Library

From your Prism3D checkout, start the workshop as usual:

```sh
docker compose up --build -d
```

On a fresh installation, Compose and Helm provision **Workshop Library** in
private persistent local storage. The same Projects process hosts Storage in
bundled and standalone Projects. There is no RustFS dependency or storage key
to supply for the local Library.

When running `project-service` outside the image, set `PROJECT_STORAGE_DATA_DIR`
to an absolute private (`0700`) directory on local disk, owned by the service
user, with a dedicated empty `library` subdirectory for the first start.
The release keeps the catalog outside that subdirectory.

**Existing Libraries:** This managed Storage release is fresh-only. It does
not move or adopt data from an older Projects filesystem, S3/RustFS bucket, or
database. Keep the original database, files, settings, keys and compatible
release intact. See [Upgrade and restore](deployment.md#upgrade-and-restore)
before changing URLs or volumes. Don't point a fresh Projects database at a
legacy Library to try to attach it.

## Local designs on earlier releases

These instructions apply only to upgrades between earlier Projects releases.
They do not enroll a Library in managed Storage.

Projects applies migrations 14 (local designs), 15 (grouped import receipts), 16 (revision credit and legacy reviews) and 17 (starting from a saved revision) before it starts listening. **Do not run old and new Projects instances together.** Older instances may expect a listing URL, miss a grouped retry, require a declaration or reject large originals. Existing private reviews stay in the database but are no longer collected or enforced.

**Do not roll back just the binary.** After a save above 64 MiB, a version with the former file limit cannot download or move that original, even with the same database and storage. The revision, receipt and bytes are still there. Restart a compatible version to regain access without losing later saves.

An instance older than migration 17 cannot restore a snapshot containing a revision copied from another history. It omits the required source reference. If this happens, the snapshot is intact. Stop the old instances and retry the restore on the upgraded service. Disabling new copies does not fix restores of existing snapshots.

1. Pause imports and edits, including edits to working files. Drain requests and stop all old Projects instances. Capture a consistent, restorable backup of Postgres, every managed bucket and folder, working directories, storage keys and the configuration that binds them. Coordinate other writers to the shared database when taking or restoring a backup.
2. Start the upgraded service with the same database, keys and storage bindings. Upgrade the other Projects instances and web assets together. Before reopening writes, check the configured locations, open an existing project and verify a known download.
3. If the upgrade fails, keep writes paused and preserve the upgraded database and matching storage. **Prefer a forward fix** that understands the applied migrations. An older binary will reject the newer migration history even before the first local save. Do not edit `_project_migrations`, restore the old constraints or invent URLs to make old readers work.

If reverting is unavoidable, first back up the current state separately. Restore the coordinated pre-upgrade backup with its matching services, storage bindings and keys. This loses later writes in the restored system, including other workshop changes if Postgres is shared. Blobs alone cannot recover project membership, revision history, receipts or snapshots. Keep the upgraded backup for recovery with a compatible release.

## Find your projects

Choose **Library → Projects** (`/library`) to browse saved projects or **Library → Discover** (`/library/discover`) to search model sites. Existing `/projects`, `/projects/` and `/projects/discover` bookmarks still open Discover. Older Library, import, individual project and Workspace links still work.

**Search projects** matches the title, creator, source and initial file license. If the initial save has no license text, Library shows its supplied license URL instead. You can search for part of that address without opening it. Other files can have different terms; expand [Attribution](#check-attribution) on the relevant save to see them.

**Workspace → My Designs** (`/workspace`) is your personal work list. Even with many saved projects, the list starts empty. **Browse Library** opens your saved projects without adding anything to the list.

**Workspace → Print uploads** (`/workspace/uploads`) lists the sliced files you uploaded without a project: `.gcode`, `.bgcode` and sliced `.3mf`. Only you can see them. An upload you never use is removed after 30 days. **Pin** it to keep it, or **Discard** it yourself and **Recover** it within 7 days. A file that a print needs is always kept.

Library (including Discover) and Workspace require your Prism3D profile even when **Require sign-in** is off. Sign in to continue to the requested page, or choose **Back to workshop**. You don't have to turn on sign-in for everyone. On a phone, open **Menu** to switch destinations.

## Add files to Library

1. Open **Library → Projects → Add to Library**. Drop files or use **Choose files**. A CAD original, its STEP and mesh exports, and two 3MF print profiles can share a project without sharing a revision history. No listing or community account is required. For a bookmark without files, choose **Save a link only** instead.
2. Review the selection on your device. To start a project, choose the **Initial file** that represents it in Library. Files with matching names but different extensions can start in the same model. Check **Placement** on each other file: keep it in the first model or under **Project files**. Duplicate names stay separate.
3. To add to an existing private project, choose it under **Project**. Pick a model, leave a file at project level or choose **Update** with the exact earlier revision. Only a matching extension is eligible. Two selected files cannot update the same history. To keep an alternate print profile, add it as a new file instead.
4. Use **Edit details** on any file to add its creator, profile author, listing or license. All are optional. Check the storage location, then choose **Save to Library**. Only this step transfers files. An existing project keeps its storage location.

You can add up to 32 designs to one project at a time, including the contents of one ZIP. Review includes every design in the ZIP. To omit a member, remove the ZIP and add the files separately or make a new archive. Library saves each member's original bytes, not the enclosing ZIP. The server validates the entire selection before committing it.

If confirmation is interrupted, check the original receipt before sending the same selection again. Do not start a second import just because the response was lost. A confirmed save opens the project; it does not create a My Designs item or send anything to a printer.

### Start from a saved revision

In **Add to Library**, choose **From a saved revision**. Select a private project you can edit and the exact save you want, including an older revision. If the original was never retained, Library won't substitute a rebuilt file.

- **New project:** give the project a name and check **Save to**.
- **New model:** choose an existing private project (including the source project) and give the model a name. It uses that project's storage.

**Save to Library** copies the original on the server and starts an independent history. It neither changes the old file nor follows its later edits. Use **View source revision** to return to the original while you still have access. **Attribution → Source credits** keeps the public credit with the copy even if the link is no longer available.

## Work on a design

1. In **Workspace**, choose **Add a design**. Choose **Write an idea** for a title and optional private note, **Save a link** to include a web address, or **Choose from Library** to work on a saved project. No file is required for an idea or a link. Saving a link stores text only: Prism3D does not open the site or download a model.
2. Choose **Resume** on an active design, then **Edit details**. You can change the title, address, note, stage, priority, printer type and material. These details are private, even when someone else can read the same Library project. Preferences do not assign a printer or reserve filament.
3. Choose **Reorder** when you have at least two active designs. Use **Move up**, **Move down** or the arrow keys, then **Done**. Priority never changes the order.

Move between **Idea**, **Design**, **Preparing**, **Testing** and **Ready** in any order. Ready does not mean complete and never starts a print.

**Set aside** keeps your progress for later. Choose **View details → Resume** to return to active work. **Complete** is separate; use **View details → Reopen** to work on a completed design again. **Remove** deletes only your personal item and its notes, never a Library project or file.

If a save is interrupted, use **Retry save** to repeat the same request, not **Add a design**. If another tab changed your list, refresh before editing again. If a Library reference becomes unavailable, you can still read your own notes and detach the reference.

### Link a Library reference

From a project in **Library**, choose **Add to My Designs**. Or open an existing personal design and choose **Link to Library** or **Change reference**. Select a project, then choose what to return to:

| Reference | What **Open project** shows |
| --- | --- |
| Project | The project as it is now. |
| Model | The selected model, including its current files. |
| File revision | The specific save you chose, even after another revision is added. |
| Snapshot | The named selection of files and revisions captured together. |

Check **Selection** before saving. Give each new experiment a private title, even when two experiments use the same file. **Save reference** on an existing design changes the link, not the design’s notes or priority. A reference doesn’t copy a file, pin it against cleanup or grant access.

Choose **Resume → Open project** to return to the selected work. If the selection is gone or you no longer have access, My Designs shows **Reference unavailable** instead of substituting the latest version.

## Import a model

1. To browse without importing, choose **Open on site**. To keep the listing ready for a download, choose **Import this model**. The listing opens in a separate window or tab. If it doesn't open, use the site link in the import dialog.
2. Sign in on the original site if needed. On MakerWorld, choose a print profile or design files. On Printables, check the model's files. Download using the site's own controls and wait for the download to finish.
3. Return to Discover. Drop completed files or a ZIP into the dashed box or use **Choose files**. If your browser's Downloads panel supplies a link instead of a file, drag from your file manager instead.
4. Review the files, placement and destination. The listing is filled in for each file in the initial selection. Use **Edit details** to change or clear it for an individual file. Check any files added later separately. Choose **Save to Library** to transfer the files. Your local copies stay on your device.

To bookmark a result instead, choose **Save a link only** on its card or in model details. Check the title and address in My Designs, then choose **Save link**. This stores a private reference without opening the site, fetching a preview or creating a Library project.

Library doesn't reject a file based on its download size. Large transfers still need enough time and temporary storage. A ZIP or 3MF can expand to many times its original size, so Projects limits how much it unpacks. If you reach that limit, try a smaller bundle, add the files separately or re-export the 3MF.

If Projects reports a temporary storage problem, check free space on the **Projects server**, not just the Library destination. An upload and its staged copy can exist at the same time. Free up space or provide a larger temporary volume and retry.

When a MakerWorld result links to a specific profile, Discover shows its number beside the title. This identifies the link, not the file. If you download a different profile, use **Import 3MF** with the correct listing address for a new project, or [save it in an existing project](#compare-an-updated-download). Projects doesn't read the other tab or track your downloads.

If the connection drops, Projects checks the receipt without uploading again or reopening the Inbox. **Check receipt** repeats just that check. **Retry import** is available only after the service confirms there's no receipt for the same profile. If you dismiss an error, **Resume import** on that search result brings the attempt back. After leaving the results or switching profiles, check Library before starting over.

For files you already have, use [Add to Library](#add-files-to-library). **Discover → Import 3MF** still accepts one completed 3MF with a listing URL. Choose the file, paste the address, check **Save to** and select **Save project**. Leave the name, creator or license blank to use information in the 3MF when available.

Both paths open the saved project. Under **Files**, choose:

- **Download original** for the exact 3MF you imported, even if the file has since disappeared from the Inbox or your computer. Expand **SHA-256** to copy its checksum. Compare it with `shasum -a 256 "your file.3mf"` on macOS or `sha256sum "your file.3mf"` on Linux.
- **Download 3MF** for a package rebuilt from the saved parts. Its ZIP metadata and checksum can differ from the import. This is the only option for older projects saved before Projects started retaining original archives.

New imports use additional storage for the original archive. Identical originals share storage within a location. Moving a project includes its retained originals. If an original is missing or damaged in storage, Projects refuses that download rather than sending a rebuilt file in its place.

If your workshop has a [filesystem Inbox](#set-up-an-optional-inbox), **Choose from Inbox** lets you pick a file already on the server instead of uploading it. **Save to** still controls where Projects keeps the saved revision.

The Library lists one row per project, with the embedded cover and a short description when available. Open a row to see the full description, attribution and saved file. The selected Discover result supplies a preview or excerpt when the file lacks one; Prism3D doesn't open the listing to fill in missing details.

Opening a project saved before this feature starts reading its embedded details from the saved revision. If the page opens before slower storage responds, it checks for those details in the background. If storage is unavailable, reopen the project once storage is reachable again. You don't need to re-upload the file.

If Library says storage is unavailable, check the Projects service logs and
whether the original storage mount is present. Storage does not redirect an
unavailable location to another directory or bucket. Discover's
[search keys](discover.md) are separate.

The `projects_storage` Compose volume contains Storage's catalog and local
Workshop Library files. `projects_data` contains Projects' PostgreSQL records
and is independent. [Preserve both](deployment.md#upgrade-and-restore) along
with additional managed roots and any trusted S3 key and configuration. Don't
run `docker compose down -v` on a workshop you want to keep.

### Projects without a listing

Projects created without a listing have no external listing link. A STEP file, for example, has **Download original**, not a rebuilt 3MF. You can add representations, save revisions, capture a snapshot or link the project to My Designs just as you can for an imported 3MF.

## Browse a project's files

Open **Library → Projects** and select a project. **Files** counts logical files separately from revisions. **Latest files** adds up the latest saved size of each file when all sizes are known. It is not disk or bucket usage: older saves, compression, shared content and working copies are not counted.

Use **Find files** to search by name (including an earlier saved name), model, kind or published path. Narrow the list with **Type**, **Pinned** or **Branched**. Pinned matches a file with *any* pinned revision. A branched file has more than one tip, meaning a revision with no child. **All files** clears the selection and filters.

- **Models** groups the design's representations by their assigned model. Unassigned files appear under **Project files**.
- **Folders** groups them by where Projects last published each working copy. `/` means the project directory itself. Use the **Published path** under the project's **Relative path** to find a copy in your external editor. A working name can differ from the saved name. Folders are available only when publication and file history match. They do not list unreviewed files or prove a drive is online.
- Select a file for its latest save. Use **Show all … revisions** for its history or follow the revision map to a particular save. For example, `r2 → r4` means revision 4 was saved from revision 2, not necessarily from 3.

**Trace** opens a revision's recorded inputs and direct outputs. Follow any step to inspect its own tool, settings and connections. An edit parent is not an input. **Open in history** takes you to the exact revision, even if it was hidden by a filter. A missing input record means Projects does not know that relationship.

### Check attribution

Expand **Attribution** on a save or snapshot entry. The project header describes only the initial save. A second print profile can have a different author and license. Compare what the person entered with what the file says. “Unknown” means no claim was recorded; the profile that saved a file is not automatically its creator.

Use **Open listing** there to return to that save's source for updates, creator credit or posting a make. The link appears only for a valid listing address supplied with that save. Projects never posts on your behalf.

License information is an optional note. It doesn't change who can access or edit the project.

### Preview a revision

Choose **Preview** on a saved revision. Drag a model or use the arrow keys to rotate it. **Reset view** returns to the initial angle. A preview is not a check for printability, a slicer or an editor.

| File | What can be previewed |
|---|---|
| STL, OBJ | Geometry from the saved file, up to 8 MiB and 50,000 triangles. OBJ faces must be triangles or planar convex quads. No external material or texture files are opened. |
| 3MF | Build geometry from a single supported core model document (up to 12 MiB of model XML and 50,000 output triangles). Transforms and units are applied. Packages split across multiple model parts or using unsupported extensions may not preview. |
| PNG, JPEG, WebP | Static images up to 8 MiB, 16 million pixels and 8,192 pixels on either side. |
| TXT, Markdown, CSV, G-code, SVG, OpenSCAD, JSON | Plain UTF-8 text up to 512 KiB. No markup, script or machine instructions are executed. |

If a format isn't supported, including STEP and native CAD files, download the revision and open it in a trusted application. A failed preview does not change the file, its history or its download.

## Add a file or save a revision

Open a saved project and choose **Add file** under **Files**. Add one non-empty file at a time. You can keep CAD source, STEP exports, meshes, G-code, assembly instructions, images and other supporting files together. Files stay in the project's storage location. Adding one doesn't create another Library entry or replace the imported 3MF.

Choose **Save revision** on the version you edited. You may change the name, but keep the same extension. To store a different representation, such as a STEP export of a CAD file, use **Add file** instead. Two files with the same name still have separate histories.

For example, save two different edits from revision 1. Revisions 2 and 3 both point back to 1. Neither replaces the other, and each download returns the bytes saved for that revision. You can also save a revision of the original 3MF. Its original import, cover and attribution stay intact.

If the response is interrupted, use **Retry save** for the same upload. Members with read access can browse and download revisions but cannot add files or save changes. Projects checks the structure of 3MF packages. Other file types are stored as supplied, not checked for safety, executed or sent to a printer. Only open files you trust.

### Compare an updated download

Download the file on the original site first. Open the existing project and choose what the download represents:

- For a second print profile, use **Add file**. Even an identical `bracket.3mf` gets its own history.
- For an update to the PLA profile, choose **Save revision** on the exact PLA save you want to build on. Its PETG sibling stays untouched. Choosing an older save creates a branch, not an edit to the latest save.

Select the completed file. If it came from a listing, paste its public address in **Listing URL (optional)**. Include the profile fragment when applicable. Project members can see the address, so don't paste a temporary download link or private token. Replacing the selected file clears the address.

**Matching saves** compares names, exact listing addresses and, when your browser supports it, original file contents on your device. It includes older saves and shows why each one matched. Nothing is uploaded until you confirm. Matches never change the action or parent. If you chose the wrong one, cancel and reopen the correct action.

The new save records its own listing and available embedded 3MF details, not the earlier save's license. Use **Attribution** to check them. A link in My Designs to a specific earlier revision still opens that revision.

## Organize models and trace a print

The imported 3MF starts in **Model 1**. Rename it or use **New model** for another part. Choose a model when adding a file, or change the group of an existing file. Choose **Project files** for assembly instructions, a parts list or a plate that spans several models. Changing the group keeps every revision and doesn't move the project to another storage location.

For example, to document a two-part print made in external tools:

1. Create models for the bracket and axle. Add the CAD source and STEP export to the bracket and the axle mesh to the axle.
2. When saving the STEP export, select the exact CAD revision it came from. If the file is already saved, use **Record inputs** on that revision.
3. On the plate's 3MF revision, select the bracket STEP and axle mesh revisions. On the G-code revision, select that plate. Add the tool, version and settings if known.
4. Follow **Made from** back from the G-code to the plate and its parts. **Used in** takes you the other way. A later bracket edit doesn't change the existing print's inputs.

Inputs are optional. Leave them blank if you don't know what was used. You can record up to 32 inputs from other files in the same project. Once recorded, they stay with that revision. To change them, save a new revision. The parent selected by **Save revision** describes an edit to the same file, not the files used to produce it.

Record known inputs **before** starting a project or model from a saved revision. The copy keeps the credit of the source, its parents and its inputs. You can't add inputs later to those source revisions. Save a new revision to record a different set of inputs.

## Save a project snapshot

Use **Snapshots** in **Files** to remember a combination that worked, such as “Clamp v1 — first test fit”. A writer can enter a name, add notes and choose **Create snapshot**. Names are unique within a project, ignoring case.

The snapshot takes the most recent **saved** revision of every file, even files hidden by filters. On a branched file that means the last save, not every tip. It also remembers model names and assignments, edit parents and recorded inputs. For example, if the last plate used mesh revision 2 but the latest mesh is revision 4, the snapshot keeps both: revision 4 as the editable mesh and revision 2 as the plate's input.

Save or review external changes first. A snapshot does not read the working folder. If another save gets there first, refresh and check the files before trying again. Creating a snapshot does not copy the file contents.

- **Compare with** the current project or another snapshot. Changes run from the open snapshot to the comparison target. A file added later shows as removed when comparing back to the older snapshot.
- **Mark as release** identifies a checkpoint for others in the project. This is a permanent label, not a public upload, proof of a successful print or a command to a printer.
- **Restore as new project** gives the restoring writer a separate Library entry and working directory at the project's current storage location. Choose a title and confirm. The original project and unsaved edits stay where they are. The new project starts with just you as a member. It keeps the selected files and their dependencies, not unrelated branches, other snapshots, pins or project-specific policy overrides. Revision numbers can change when branches are omitted. If publication is pending, retry the working directory in the new project rather than restoring again.
- **Download ZIP** includes a `project.json` manifest, the selected native files and older dependencies. Check the older files, source links, notes, settings and license before sharing. Filenames may be made portable; the manifest maps paths to saved names and exact revisions. Legacy 3MFs with no original are identified as rebuilt. For more than 1,000 files including dependencies or a ZIP over 512 MiB, use individual downloads.

Snapshots protect their revisions in the retention preview but share the underlying storage. They do not replace an independent backup.

## Work in an external editor

After an import, open **Working directory** on the project to find its path relative to the selected server folder or bucket. Use a mounted share or an S3 client with separately configured access to the native `Projects/` prefix only. Keep the rest of the location private to Storage. The bracketed tag separates projects with the same title. The browser doesn't mount the directory or grant storage access.

```text
Projects/Desk bracket [3e887a54f0bd]/
├── project.json
├── Models/
│   └── Clamp/
│       ├── Clamp.FCStd
│       ├── Clamp.step
│       └── Clip.stl
├── Plates/Assembly.3mf
├── Sliced/Assembly.gcode
├── Documents/Assembly notes.txt
├── Images/Reference.jpg
└── Extras/Parts.xlsx
```

Folders appear as needed. Unassigned CAD, exchange and mesh files go directly under `Models/`. Plates and sliced outputs have their own folders even when assigned to a model. Use **Download project.json** for the last published list of paths, model and file IDs, revision IDs, SHA-256 hashes and recorded inputs. Leave `project.json` to Projects. The native files beside it are editable copies. Only open files you trust.

**External changes** checks the directory when a writer opens the project. Save your work in the external editor and choose **Scan again** if the project is already open. By default you confirm each change. Only writers can see unpublished changes or accept them. You can opt into [automatic capture](#revision-policies) for edits to tracked files.

| What you find | What you can do |
|---|---|
| Modified working copy | **Save revision** stores the reviewed bytes with the published revision as parent. Keep editing the same path. |
| New file | **Add file** starts a separate history. Choose an existing model or leave it unassigned. A matching model folder is a suggestion, not proof of how a file was made. |
| Moved or renamed | **Confirm move** follows the new path without changing the saved revision, its original filename or its model. Projects suggests a move only for an unambiguous match of content and extension. |
| Missing copy | **Restore copy** recreates the file from saved bytes if the path is still empty. Nothing is deleted from history. |
| Edited older copy | Confirm that you want to branch, then **Save branch**. The older copy determines the parent. Both lines of work remain downloadable. |
| Pending | Wait for the editor to finish, then scan again. Check for an empty, linked or blocked file if it stays pending. |

Projects waits at least two seconds after a write before accepting a copy. It checks the file again when you confirm. If the bytes, project or storage location have changed, scan again and review the new result. External revisions are labeled **External edit**: the reviewer is not assumed to be the author. Adding a file never runs it or sends it to a printer.

If a file was renamed **and** edited, Projects may show a new file and a missing copy. To continue its existing history, use **Save revision** on the revision you edited and upload the changed file instead of adding an unrelated history. Browser uploads still use distinct names such as `Clamp~r2.FCStd`. The manifest identifies the newest save of each file, including a save from an earlier branch. Older copies and paths left behind by regrouping are not removed. Allow space for these copies in addition to immutable history.

**Limits:** Scans check only this project's directory, not other projects or private blobs. They skip hidden files, common temporary, lock and backup names, and likely credentials. Keep secrets outside the working directory; filename filters cannot identify all sensitive content. A scan supports up to 1,000 entries and eight path components. Incomplete listings, storage outages and a missing or altered `project.json` are errors, not evidence of deletion. For a damaged manifest, preserve the existing copy elsewhere and restore the exact **Download project.json** bytes at the project root.

**Update pending** does not undo the Library save. If a file already occupies the intended path, preserve it elsewhere before choosing **Retry update**. Check permissions and available space if storage is unavailable. An older project without a directory can be prepared by a writer with **Prepare working directory**, or on the next change. A 3MF rebuilt from legacy parts is marked `rebuilt` in the manifest, not presented as an exact original.

**Move project** publishes the latest saved revisions at the destination. It does not pick up unsaved external edits or remove files from the old location. Review and save external work in Projects before moving. A copy left at the source keeps its own revision baseline if the project returns there.

To rename the three supporting folders for **new imports only**, set `PROJECT_SUPPORT_FOLDERS` on the Projects service, for example `{"documents":"Manuals","images":"Photos","extras":"Hardware"}`. Omitted names keep their defaults. Use distinct single folder names of at most 80 UTF-8 bytes, not paths. `Models`, `Plates`, `Sliced` and `project.json` are reserved.

## Revision policies

Open **Settings → Library → Project configuration → Revision policies**. The category is **Library**, even though the address is `/settings?category=projects`. The [standalone Projects build](../development/README.md#projects-service) expects the host to provide `/settings`; it doesn't ship a separate settings screen.

1. In **Policy scope**, choose **Workshop**, a storage location by name, or **Project**. Any signed-in workshop member can set workshop or storage-location rules. For **Project**, explicitly select a project you can write to; you don't need to change the workshop defaults.
2. Choose a **File kind**: CAD source, exchange, mesh, print project, sliced output, document, image or other. For example, save every settled edit to CAD sources on your NAS but keep STEP exports manual.
3. Before choosing **Save policy**, check the target and where the effective rule comes from. **Save policy** sets the entire rule for that file kind at the selected scope. **Reset policy** removes the override so the file kind inherits again, or returns to the built-in defaults at workshop scope. If the settings changed while you were editing, reload the policies and review the latest values before saving.

A project rule wins over its current storage location, which wins over the workshop. Moving follows the new location's defaults unless the project has its own rule. Saving or resetting a policy does not start a scan or delete revisions.

**Capture** applies to stable edits of the current working copies only. Uploads and explicit saves always create revisions. New files, renames, missing copies and edits of older copies still need decisions.

| Capture | When Projects saves |
|---|---|
| Manual review (default) | Only on confirmation. |
| Every settled edit | On the first scan that sees a settled edit. |
| After a quiet period | When the file's modification time is at least the chosen number of minutes old. |
| At a scheduled interval | On the first scan with changed bytes after the interval since the last saved revision of that file. |

With automatic capture on for a current file, Projects checks about once a minute while a writer has the project visible. Opening the page and **Scan again** also check for due edits. The project's **External changes** section shows automatic-capture status and is where you scan again or review changes. This is not a background backup: it cannot recover saves overwritten between checks. Scans read and hash files, including on S3. Use manual capture if reads are expensive or if others can write to the folder without your trust. An interrupted or rejected save needs a fresh scan. **Captured automatically** does not identify an author.

**Retention** is a preview, not deletion. Keep everything (default), the last N saves per file, a rolling number of days, or progressively fewer checkpoints: all saves under 24 hours old, then the last per UTC day up to 30 days old, then the last per UTC month. The preview protects original revisions, branch tips, pinned revisions, recorded inputs, production references and snapshot selections and dependencies. Use **Pin** to protect a particular revision and the earlier saves and inputs it depends on. Unpinning removes only that pin. Even revisions outside the rule remain downloadable. No policy frees storage or changes a printer job.

**History display** can show individual revisions (default) or group consecutive saves by session. A branch or a gap of at least the configured number of minutes starts another session. Grouping never changes revision numbers, parents or inputs. The same minutes value applies to capture and grouping when both use it.

## Storage locations

Open **Settings → Library → Storage locations**. An Admin can add a location,
rename it or change the default. Use only storage trusted by the whole workshop.
People with direct access to a bucket or folder can read its contents outside
Prism3D.

**Make default** suggests that location for new projects. With multiple locations, **Save to** lets you override it for an import. If a location is unavailable, restore access or explicitly choose another. Changing the default never moves a project or redirects an import already in progress.

To move an existing project, open its detail page and choose **Move project**. You need write access. Confirm the source and destination. Projects copies all revisions and verifies the stored parts before switching the project to the new location. If verification fails, the original stays active. Fix the storage problem and use **Retry move**.

Moving a project does **not** reclaim disk space. Source parts may be shared with
other revisions. **Remove location** unregisters only an empty, unbound
connection without deleting data. You can't remove the default or a location
with project references, a pending transfer, or retained Storage evidence.

### Connect a trusted S3-compatible bucket

An operator first approves a slot for a **fresh empty, private bucket**. Use a
bucket dedicated to this Storage authority. Give the object credentials
`ListBucket`, `GetObject` and `PutObject`, but no bucket lifecycle or other
namespace privileges. The provider must enforce conditional no-overwrite PUTs.
Never share the bucket with another instance or allow other writers, lifecycle
deletion, bucket replacement, or endpoint retargeting during Storage operation,
including outstanding backend work. A verified marker does not prove this
custody. Don't opt in if the deployment cannot exclude these actions.

Supply `slots.json` like the following, and a separate file named `key` with
64 random hexadecimal digits. Keep the key and private catalog backed up
separately. Do not put object access keys in either file.

```json
{
  "archive": {
    "endpoint": "https://s3.example.org",
    "region": "us-east-1",
    "bucket": "my-dedicated-archive",
    "maximum_bytes": 10737418240,
    "bucket_replacement_excluded": true
  }
}
```

Compose: set `PROJECT_STORAGE_S3_DIR` to the absolute host directory holding
these two files (readable only by authorized operators and Projects UID
`10001`) and include `-f deploy/compose/project-s3.yaml` after `-f compose.yaml`.
The files must be regular files, not links.
Helm: set `projects.storageS3Secret` to an existing Secret with those two file
keys. At startup, Projects reads both files from the same projected Secret
generation. Configure HTTPS unless exclusively using an isolated private network:
only there may an operator set `"transport": "trusted_private_http"`. These
settings are read at startup. Stop Storage before altering a slot or the
bucket; set `bucket_replacement_excluded` to `false` before restarting if
custody cannot be established, including after an ambiguous restore.

An Admin can then add the approved endpoint, region and bucket in
**Settings → Library → Storage locations**, using the bucket's explicit access
keys. Enrollment verifies the fresh bucket and creates an identity marker.
Saved credentials are encrypted and are not returned. Use **Manage** to rotate
the keys for that same bucket. Add a different location and move projects
explicitly to change buckets. Nothing falls back to local storage on an S3 error.

### Add a server folder or mounted NAS

Create an empty, private directory on the server. Make it readable and writable by the Projects service (UID `10001` in Compose). On Linux or macOS, set `PROJECT_STORAGE_ROOTS` to a JSON object mapping friendly folder names to absolute paths **inside the service**. For example, in `compose.override.yaml`:

```yaml
services:
  projects:
    environment:
      PROJECT_STORAGE_ROOTS: '{"Workshop NAS":"/mnt/models"}'
    volumes:
      - type: bind
        source: /srv/nas/prism3d
        target: /mnt/models
        bind:
          create_host_path: false
```

Mount the NAS before starting Projects. Recreate the service with `docker compose up -d --no-deps projects`, then choose **Add location → Filesystem**, enter a location name, select **Workshop NAS** and choose **Test and save**. The browser sees only the configured folder names. Roots must not overlap or use symlinks. The filesystem must support atomic no-replace renames and syncing directories.

This is managed storage, not an Inbox. Working directories require directory locking and atomic renames. Projects creates private directories (`0700`) and files (`0600`). Making the parent group-writable does not grant access to new copies. For a NAS, expose only the intended project's working subfolders through an authenticated share that maps authorized editors to the service UID. Don't expose the storage root or grant access to the top-level blobs. Keep `project.json` service-managed.

Back up the entire directory, including the hidden `.prism3d-storage` identity marker. A missing or different marker makes the location unavailable. Keep the configured folder name stable; change the display name in **Manage**.

## Set up an optional Inbox

An Inbox is a folder of ordinary `.3mf` files that the Projects server can read. It can be on a mounted NAS. It is **not** permanent Library storage, and it does not let the server see a browser's Downloads folder. To use it, save or copy a completed model into the shared folder from your computer. A local-only download still needs drag-and-drop or **Choose file**.

On Linux or macOS, create a dedicated input folder and give the Projects service (UID `10001` in Compose) permission to list and read it. Keep it separate from every managed storage location and other Inbox. Mount it read-only. For example, add this to `compose.override.yaml`:

```yaml
services:
  projects:
    environment:
      PROJECT_INBOXES: '{"Shared models":{"path":"/mnt/incoming","access":"workshop"}}'
    volumes:
      - type: bind
        source: /srv/nas/incoming
        target: /mnt/incoming
        read_only: true
        bind:
          create_host_path: false
```

**`"access":"workshop"` allows every signed-in member to see and import the files.** For a private Inbox, replace `"workshop"` with a nonempty array of allowed profile UUIDs, for example `["d4464fe5-f670-41c5-a3a0-becd71e938ff"]`. Use actual profile IDs, not names. In a bundled installation the operator can look them up with `docker compose exec postgres psql -U prism3d -d prism3d -c 'select id, name from profiles'`. File share permissions are separate from Projects access.

`PROJECT_INBOXES` accepts multiple named entries. Each needs its own absolute path inside the service and an access setting. Recreate Projects with `docker compose up -d --no-deps projects` after configuration changes. Leave the setting unset to disable the feature.

1. In a Discover import, use **Choose from Inbox**. Choose the folder if there are several. Use **Select** on the file you want. Check the original listing and destination, then choose **Save to Library**.
2. Alternatively, in **Library → Projects → Add to Library**, use **Choose from Inbox** and select a file. Review the destination and optional credit, then choose **Save to Library**. The server copies the selected version; your browser doesn't upload a copy.

Use **Refresh Inbox** after a transfer completes. Only files directly in the folder are eligible. Hidden files, links, empty files and files modified in the last two seconds are excluded. If the folder's clock is ahead of the server, Projects waits two seconds and lists only future-dated files that stayed unchanged. For reliable handoff, transfer under a temporary name, then rename to `.3mf` when complete. The server checks that the selection hasn't changed and validates the 3MF before saving.

If the file changed or the package is invalid, refresh the Inbox and choose a completed 3MF again. If the problem is a form field or destination, correct it without reselecting the file.

The Inbox is read on request. There is no watcher, automatic import or cleanup. A saved project is independent of the original: you can remove the input yourself after verifying the save. **Retry import** repeats the same attempt, but starting a new import of the same file creates another project.
