# Development

[`prism3d-app/prism3d`](https://github.com/prism3d-app/prism3d) `main` is the source. See [Contributing](../../CONTRIBUTING.md#open-a-pull-request) for submitting a change and [CI and tooling](ci.md#today) for required checks. GitHub Actions publishes coverage on `main` without repeating the PR matrix. CodeRabbit and Repowise report separately. CodeQL scans `main`, not pull requests. `main` rejects a direct push, a force-push, and deletion. A second approving review is not required.

The workspace includes `crates/prism3d`, `apps/filament/service`, `crates/filament`, `apps/projects/service`, `crates/ai` for [AI providers and invoice reading](#ai-provider), `crates/identity` for the shared sign-in implementation, and `host/service` for the bundle's host wiring. Integration tests share disposable Postgres and a test filament catalog through `crates/test-support`. The filament and project services keep their own migrations and history tables ([ADR 0015](../adr/0015-filament-service-process.md)). `host/web` assembles the releases; each app owns its Lit screens and elements ([ADR 0008](../adr/0008-frontend-composition.md)). A printer-protocol crate waits for its own issue. See the [coding guides](typescript.md), [test rules](testing.md), [CI checks](ci.md) and [repository layout](code-structure.md#repository-layout).

For [local checks](ci.md#local-shortcuts), run `just` to list commands. Try `just setup` and then
`just web printers` or `just check printers`. The shortcuts are optional: `bun install --frozen-lockfile`
and `bun run check` still check the whole web workspace, and `bun run fix` applies the safe fixes.
`python3 -m tools.ci.ratchet source` checks file sizes and the other [ratcheted rules](ci.md#ratchet).

The same list has commands that [start the apps from a checkout](ci.md#local-shortcuts): `just up` for the
workshop, `just filament-up`, `just projects-up` and `just printers-up` for one app, `just dev` for the Vite
servers and `just site` for prism3d.app.

## Workshop permissions

The [workshop permission contract](workshop-permissions.md) distinguishes admission from permission to act. In an open workshop, Guests can monitor Printers and Filament, not change inventory or operate equipment. Members can maintain inventory and operate authorized idle printers. Admins manage grants, equipment and shared integrations. Projects checks file access separately.

## Direct printing: Moonraker transfer

The released [Production queue](production-queue.md) is read-only. There is no
shipped transfer, bed review or start workflow and no legacy dispatch schema to
enable one. The Machines-internal Moonraker transfer and [U1 preflight](#u1-transfer-preflight)
remain exercised with loopback devices. Upload verification is not authority to
start or proof that a physical print took place.

The Projects compatibility socket still uses `/run/project-staging`. It trusts
the workshop to assert the session profile. Never mount it in a proxy, expose it
over TCP or put it in a user-accessible storage root. Standalone Projects leaves
`PROJECT_STAGING_DIR` unset and needs no printer service.

### U1 bed clearance after transfer

The retired workflow's review is not a current feature. The [protected
dispatch contract](protected-dispatch-v1.md) describes the intended boundary.
A camera advisory or a printer card's plate-clear flag does not approve a start.

### Single-use U1 start authorization

The fresh baseline does not install a Production attempt journal or start
caller. The [dispatch status contract](module-contracts.md#machines-dispatch-status-v1)
requires reconciliation, not replay, after an uncertain start.

### Print history recording policy

Admins choose **Settings → Printers → Print history** for the whole workshop. The printer service owns `GET /api/printers/recording-policy` and `PUT` on the same path. Both return `threshold` and an opaque `revision` UUID. Send the current revision with the new threshold. A stale edit returns 409: refresh and review rather than replaying the write. This is not a profile preference.

The printer session snapshots the policy when it opens an observed job. Changing it does not reclassify an active or past job. The session uses the same evidence for a direct print and one started elsewhere:

| Threshold | Evidence |
| --- | --- |
| `acceptance` | The printer first reports the job printing or paused. A queue entry, upload or command reply without an observed job is not a history entry. |
| `first_flow` (default) | Moonraker reports a positive numeric `print_stats.filament_used` for the job. Heating, file progress, elapsed time and planned amounts never qualify. Bambu and PrusaLink do not yet supply this evidence; use another threshold to record those jobs. |
| `completion` | The printer reports successful completion, not cancellation, error, disappearance or replacement. |

The `recorded_prints` view reports physical print history from the Machines-owned `jobs` journal. Use the view's `id` for the physical job. An interrupted print that crossed the threshold stays recorded; a cancellation before it remains an attempt only. Existing observations without a policy are not backfilled. The view does not expose Production, project, or operator associations. The policy does not control filament settlement, issue a start, release storage or count fulfilled plates. Retention delivery is separate.

Run `cargo test -p prism3d --test jobs recording::` with disposable PostgreSQL and the loopback printer.

## Production Queue

Prism3D owns [plate requests](https://github.com/prism3d-app/prism3d/issues/366). One submission groups one or more selected plates. Each request asks for successful **copies of that plate**; a plate containing six objects requested four times needs four accepted jobs, not 24. A production job reserves one copy on one printer. It is neither a second machine history record nor a [dispatch instruction](../adr/0009-sliced-file-event.md#dispatch-requires-confirmation).

`GET /api/production/queue` is read-only and requires a current Member or Admin session, even in an open workshop. Read up to 50 requests in submission order, then pass the last `position` as `?after=`. Group by `submission_id`. Refresh from the beginning to see changes to earlier requests. Rows include completed work. They expose operational counts and printer IDs, not submitter identities, file identifiers, requirements, downloads or rejection notes.

- `remaining` is `requested - completed`. It includes `claimed`, `unclaimed` (copies not yet attempted) and `needs_replacement`. A claim is a reservation, not evidence that printing started. `claimed_printers` can contain more than one printer. New requests are unassigned at normal priority.
- `failed`, `cancelled` and `rejected` count past outcomes, including jobs already replaced. A replacement names one unsuccessful predecessor on the same request. It cannot be claimed twice. Rejecting a previously accepted plate requires a reason and removes its credit; it never changes the printer's record.
- `access_hold` means the submitter is missing, suspended or no longer has the recorded grant version. Reconciliation can still finish. A false value is not proof of current file rights, machine compatibility or safety.

There is no submission route, scheduler or automatic correlation with observed
jobs. The [inactive queue](production-queue.md) uses its own database (SQLite
by default, PostgreSQL by opt-in) and does not authorize machine commands.
Test the admitted read with
`cargo test --locked -p prism3d --test production_queue` against disposable Postgres.

## About build metadata

The shared sidebar reads public metadata baked into the web assets. Set `VITE_PRISM3D_VERSION` and/or `VITE_PRISM3D_BUILD` in the environment for `bun run build` (or supply them as Docker `--build-arg` values) when the installed version or build identifier is known. Leave them unset for builds without that metadata.

Once publishing through GitHub Releases, set `VITE_PRISM3D_PUBLISHED=true` for published builds. Set `VITE_PRISM3D_RELEASE_TAG` to the matching GitHub tag when known; otherwise Release notes points to the releases list. Untagged development builds should not set the published flag. The app does not look up releases at runtime, and the build arguments must not contain secrets.

## Projects service

The [Library intake contract](library-intake.md) describes single-file and grouped imports, per-revision attribution and compatibility checks. The routes and behavior below describe the current implementation.

`docker compose up --build -d` starts Projects with the workshop. On a fresh
install, the Projects process hosts one managed Storage authority using a private
SQLite catalog and persistent local Library; no object server is required. The
proxy does not wait for Projects. Caddy routes `/library`, `/workspace`,
`/projects` and `/api/projects/` to it without publishing its port. Bundled
Projects uses the existing Prism3D session, so a person who has signed in with a
passkey does not sign in again. The bundled build opens
[Discover](https://prism3d.app/docs/projects/model-communities/) at `/library/discover` and
[Library](https://prism3d.app/docs/projects/find-project/) at `/library`.

The Projects page and API use `GET /api/session/profile`, which checks the caller's session independently of the workshop's **Require sign-in** switch. A valid session supplies the trusted profile header. Without one, page requests go to sign-in with a return address and API requests return 401. The optional Projects panel in an open workshop's Settings stays hidden for anonymous visitors. Filament API client management still requires workshop-wide sign-in. Upgrade `prism3d` and reload the proxy's Caddyfile together.

Library and Workspace use the same owner build, `bun run --filter @prism3d/projects build` from the repository root. Its manifest publishes the route layout and the elements that own Projects data and actions. The layout only places elements. To prove the owner in isolation, build the app, run `PRISM3D_BARE_APP=projects bun run --filter @prism3d/host build`, then run `(cd e2e && bunx playwright test -c projects-bare.config.ts)` with the fixture port free (or set `PROJECTS_BARE_PORT` to an unused port). This supplies a fixture session and Projects API without the release frame, Settings or other apps.

Keep `/projects/assets/` for the release's static files. Standalone proxies must forward the short page paths as well as existing `/projects` bookmarks. `/projects`, `/projects/` and `/projects/discover` still open Discover. Add new page paths explicitly in `project-service`; unknown paths and missing assets must not fall back to Discover.

Projects defaults to its own local SQLite file. An explicit `DATABASE_URL` selects its dedicated PostgreSQL database with SQLx history in `public`. The standalone web document, assembled by `host/web` in the root `bun run build`, places the same Projects build with the shared Lit frame, sign-in and Settings. It expects a trusted Host and proxy to supply identity and admit `/settings` and Projects routes. Run `sh e2e/run-projects-standalone.sh` to exercise that contract with the real Projects service and disposable local identity and Projects databases. The fixture is not a production standalone distribution: Compose and Helm installation, Home Assistant-only identity, and production upgrade and recovery remain [#500](https://github.com/prism3d-app/prism3d/issues/500). Do not expose the service directly or accept profile headers from clients.

Discover shows transient web results only. [Built-in SearXNG and hosted search](../../deploy/alpha/discover.md) are independent. Compose sets `PROJECT_SEARXNG_ENABLED=true` and mounts `/run/project-search/searxng.sock` for Projects to call SearXNG. Keep SearXNG on its own network: it needs internet access, but must not reach the Projects listener that trusts Caddy's profile header. Run `python3 -m tools.packaging.project_search` to check network separation and socket access without submitting a search.

`POST /api/projects/discover/search` requires a provider, a query and selected domains. `page` starts at 1; `next_page` is null at the end. A partial result indicates upstream failures. A provider outage never triggers automatic fallback. Only Brave-proxied preview URLs are accepted, regardless of the selected provider. Do not fetch community pages or persist search history.

Optionally set `PROJECT_DISCOVER_COMMUNITIES` to a JSON array of `{ "name": "...", "domain": "..." }` entries to replace the default MakerWorld, Printables, Thingiverse, MyMiniFactory and Snapmaker Space filters. Custom communities added in Settings are private to each profile. `PROJECT_WEB_ROOT` points the binary at the built Projects app when running outside the image.

Library accepts a local 3MF, its listing URL and the selected `location_id` to create a project's first file revision. Older clients omitting the location use the workshop default. The `project-service` 3MF codec stages package parts as gzip blobs keyed by the SHA-256 of their uncompressed bytes. Projects writes the blobs to a [private S3 bucket or managed server folder](../../deploy/alpha/projects-library.md#storage-locations) and records the part paths, hashes, and sizes in the revision manifest in its own database. Rebuilding verifies the size and hash of each part; it doesn't rewrite slicer settings or geometry. ZIP container metadata can change. See [3MF round-trip testing](3mf-round-trip.md) for the comparison on real downloads.

New imports also store the incoming 3MF as a separate gzip-wrapped blob under the same content-addressed keys. The Library response includes `original: {file_name, size, sha256}` for those revisions. `GET /api/projects/library/{id}/revisions/{revision_id}/original` checks membership, size and the hash of the exact ZIP bytes before serving the attachment. It returns 404 for an inaccessible revision or a legacy import with no original, and 503 for a missing or corrupt blob. The existing `/download` route still rebuilds the revision from its parts. Neither route needs to contact the listing site or read an Inbox again.

When [Inboxes are configured](../../deploy/alpha/projects-library.md#set-up-an-optional-inbox), `GET /api/projects/library` includes the current profile's authorized folder names in `inboxes`. `GET /api/projects/inbox?name=...` lists eligible files on request. To import one, replace the multipart `file` with `inbox`, `inbox_file` and the listed `inbox_version`, and supply an explicit `location_id`. The listing URL, upload header and import receipt rules still apply. An invalid package or changed selection returns 422 with `code: "invalid_file"`; other validation errors keep the selection and show the server's `error` text. A stale storage location returns 409. The browser never submits a server directory path.

### Stage a private sliced file without a project

`POST /api/projects/artifacts` stores one deliberately selected device file. Use `X-Prism3D-Upload: 1` and echo the current `X-Prism3D-Import-Scope` from `GET /api/projects/library`. Ownership comes from the session. Send exactly three multipart fields:

| Field | Value |
| --- | --- |
| `upload_id` | A new UUID for this decision. Keep it across retries. |
| `location_id` | The selected UUID from `GET /api/projects/storage/destinations`, not a path or object key. |
| `file` | One named `.gcode`, `.bgcode` or `.3mf` file. |

The response is `201` with `id`, `profile_id`, `location_id`, `scope` (`private`), `origin` (`device`), `kind` (`gcode`, `bgcode` or `sliced_3mf`), `original` (`file_name`, `size`, `sha256`) and `plates`. A plate has a `number` (null for a loose toolpath) and an optional `generator` string from a `; generated by` comment. Treat that text as an unverified claim. Do not infer settings, machine compatibility or reproducibility.

Decoded toolpaths must be UTF-8 text without binary controls, with lines up to 64 KiB and a space-separated `G1`, `G2` or `G3` move (including zero-padded forms such as `G01`) with a numeric X or Y and nonzero E. A validated 3MF must have at least one `Metadata/plate_N.gcode` part with a positive plate number. Inspect every toolpath and reject ambiguous names, unsliced packages and unsupported formats (`422`). This is a storage check, **not** a printer safety check.

Standalone [Prusa BGCODE v1](https://github.com/prusa3d/libbgcode/blob/main/doc/specifications.md) accepts INI metadata, plain or canonical MeatPack toolpaths, and uncompressed, zlib or Heatshrink 11/4 and 12/4 payloads. Check CRC32 when present. Limit stored and uncompressed blocks to 1 MiB each, 32,768 blocks and a 256 MiB processing budget including decoded text. A thumbnail signature is not image validation. Keep the original binary, not a text conversion. Binary toolpaths inside 3MFs are not supported.

Repeating the same upload ID for that profile, filename, exact bytes and location returns `200` with the original receipt, even if storage is now offline. Changed intent or an unknown location returns `409`. A different upload ID creates an independent artifact even for identical bytes. Once an upload is discarded or expired, repeating its ID returns `410` instead of bringing it back; choose the file again with a new ID. A failed transfer publishes no receipt. Retry a lost response with the same fields.

Only the submitting profile can `GET /api/projects/artifacts/{id}` or `GET /api/projects/artifacts/{id}/original`; other profiles receive `404`. Downloads verify the original size and SHA-256 before sending an attachment. Missing or damaged bytes return `503`, never a rebuilt ZIP or another file with the same name. The selected location stays in use. An upload stays available for the periods in [upload retention](#upload-retention-and-recovery).

This API does not create Library entries, working copies, queue items, dispatch instructions or print history. It cannot archive an observed printer job. See [the storage and handoff contract](../adr/0023-project-app.md#standalone-artifacts-and-print-retention).

### Upload retention and recovery

The periods are fixed. There is no setting for them.

| `state` | Meaning | `removes_at` |
| --- | --- | --- |
| `kept` | At least one of the `reasons` below applies. | null |
| `unused` | Nothing needs the file yet. | 30 days (720 hours) after it was uploaded, unpinned, recovered or released by a print, whichever is latest |
| `discarded` | The uploader discarded it and can still recover it. | 7 days (168 hours) after the discard |

`reasons` lists `pinned`, `library` (attached to a project), `print` (waiting or running), `unconfirmed_print` (the start or outcome is unknown) and `recorded_print`. Any reason overrides both periods.

- `GET /api/projects/artifacts` returns the current profile's uploads as `{"artifacts":[...]}`, newest first, and the profile's `X-Prism3D-Import-Scope`. Each has the upload's fields plus `uploaded_at`, `state`, `reasons` and `removes_at` (UTC).
- `GET /api/projects/artifacts/{id}/retention` returns those three fields for one upload.
- `PUT` the same path with `{"discarded":true}` or `{"discarded":false}` to discard or recover. Repeating a choice does not move its deadline. Discarding a kept upload returns `409`. Recovery starts a new 30-day period.

Only the uploader can use these routes; an Admin gets `404` for someone else's file. A discarded upload can be viewed and downloaded, but must be recovered before it can be pinned, attached or printed. After `removes_at` passes, every route returns `404` and no new print can use the file. A print recorded late still makes its file `kept` again, until its bytes have been handed to cleanup.

The `project_artifact_retention` view works out the state on each read, so access ends on time even if cleanup is late. Anything that takes a new hold or link must lock the artifact row first and check the view in a later statement.

### Removing unused files

Projects checks for files to remove five minutes after it starts and then every hour. It handles two cases:

- **Expired print uploads.** The upload gives up its location for good. Its row stays, so a delayed retry still gets `410`, but the file can no longer be recovered.
- **Unfinished uploads.** Before writing, a print upload or a file added to Library records its content hashes in `project_storage_cleanup`. The transaction that saves the upload clears that entry. Anything left is checked after 24 hours. Copies and moves between locations are not covered.

Cleanup only considers hashes that Projects recorded. It never lists a bucket or folder to look for unknown content, so other objects in a bucket are left alone. For each location it:

1. Skips the location if storage doesn't answer in time or a transfer is using it. A folder that stalls is left alone until the earlier attempt returns, so it never holds more than one worker. The entry waits for the next pass.
2. Takes the location row exclusively. Every writer and every new reference holds that row until it commits, so nothing can start using a file halfway through. Two S3 addresses can name the same bucket, so all S3 locations are locked and checked together, and nobody can add a location until the deletion ends.
3. Keeps every hash that a revision or upload there still uses. One unreadable manifest keeps everything. A hash that only another S3 location uses is kept too, and checked again a day later in case that is a different bucket.
4. Deletes the rest, then clears the entries. Deleting a file that is already gone succeeds, so an interrupted pass can simply run again. On shutdown the service finishes the current pass first. A folder that stalls during a deletion can hold that up until the container runtime stops the process, which is safe.

An S3 deletion that times out can't be called back. If the provider still carries it out later, after someone has stored the same bytes again, those bytes are lost. Projects doesn't retry a deletion within a pass, which keeps that window small but doesn't close it.

On a server folder it also removes `.pending-` files older than 24 hours from the top of the folder. It leaves project working folders alone, because people edit those. Removing a storage location drops its entries and leaves its files where they are. Several Projects instances on **one** database can run cleanup safely.

**Give every installation its own bucket or folder.** Content is stored by its hash, so a second installation, or a restored copy of the database that still points at the same bucket, can remove files the other one uses.

New code that writes content must call `settings::reserve` first and keep that transaction open until its records commit.

### Attach a staged artifact to an existing project

`POST /api/projects/library/from-artifact` is a separate, explicit copy. Send the same upload and profile-scope headers as staging and a JSON body (up to 64 KiB):

```json
{
  "import_id": "6428c450-8b1d-4bdf-8d2c-382a7084c4ce",
  "artifact_id": "7f8bbaba-e323-45ff-b70d-efb68bca7288",
  "project_id": "ab691cb3-7f96-44d5-ac42-8f37fce142dc",
  "location_id": "3cd59eb4-696a-4fc1-b256-7ba9827d600d",
  "location_revision": "292b6cd9-dbf8-42f8-84a2-1524330797ad",
  "generation": 4
}
```

Use the destination project's location and binding revision and its current `/files` generation. Optionally include `model_id` from that project. Only the artifact's submitting profile can attach it, and the destination must be private to that writer. The service verifies the original bytes and any 3MF manifest and copies them into the project's managed location. It never moves the private file or substitutes a rebuilt archive.

Success returns `201` with a [grouped receipt](#import-a-reviewed-group-of-local-designs) containing one entry whose `id` is `import_id`. Replaying the same decision returns `200` without another copy. A changed decision, stale project or shared destination returns `409`; missing source access, write access or model returns `404`. A storage failure returns `503` without publishing the attachment. Recover a lost response through `/api/projects/library/receipts/{import_id}` before choosing a different import ID.

Each attachment starts a separate `sliced` file with `local_upload` origin, no edit parent, and the original acquisition time, device method and `attribution.slice` (`kind` and `plates`). Only the original submitter sees `source_artifact_id` in `/files`. A snapshot restore preserves the link. Working manifests and exports contain the project copy and its credit, never the private artifact ID. Nothing is queued or dispatched.

### Start a project with a local design

`POST /api/projects/library/local` starts one writer-private project from a local file, including a completed download. The person chooses the file and destination. Saving doesn't submit work for printing. **Add to Library** and Discover results use the grouped route even for one file. The manual **Import 3MF** form retains its single-3MF listing contract.

Read `X-Prism3D-Import-Scope` from `GET /api/projects/library` before selection. Send it unchanged with `X-Prism3D-Upload: 1` and these multipart fields:

| Field | Meaning |
| --- | --- |
| `import_id` | Fresh UUID per intentional import. Retain it until the outcome is known. |
| `location_id` | Explicit destination UUID from `GET /api/projects/storage/destinations`. Never substitute a new default. |
| `file` | One nonempty file. CAD (`fcstd`, `f3d`, `scad`, `sldprt`, `sldasm`, `ipt`, `cad`), exchange (`step`, `stp`, `iges`, `igs`), mesh (`stl`, `obj`, `ply`) or `3mf`. |
| `title`, `creator`, `license`, `source_url` | Optional attribution. Omit an absent listing. If supplied, the URL must be HTTP(S) without credentials and is never fetched. |

The session identifies the writer, not the designer. A missing, repeated or mismatched scope returns 412. A successful save returns 201 and a Library project. Local receipts include the project `id`, logical `file_id` and initial `revision_id`, not the latest save. The `kind` field is `source`, `exchange` or `mesh` for opaque files; omitted means `print` for compatibility with existing 3MF projects. A missing `source_url` is JSON null, including in working manifests and snapshots. New imports use `attributed_import` even when credit is unknown. Older clients explicitly sending `storage_basis=own_design` retain that origin and retry identity.

After a lost response, `GET /api/projects/library/receipts/{import_id}` returns the current project with the original revision ID, without another upload or Inbox read. This works for both import routes. Only the importing profile with current membership can read the receipt. Retrying the same local selection returns 200 after commit; changing the bytes, filename, attribution, title or destination under the same ID returns 409. Legacy listing retries still replay by ID. Never switch routes on retry.

**Retry import** checks the receipt first. Pin `X-Prism3D-Import-Scope` from the Library read to the original attempt. The legacy listing POST and receipt GET accept this header and reject a mismatch with 412. Only a missing receipt echoes the scope on 404. A plain 404 may mean lost access or an older server. Only an explicit retry of the existing listing workflow can resend the unchanged request after a matching scoped miss. Keep the original attempt locked on any other lookup failure or a rejected replay. A moved project's receipt can legitimately show a different location.

### Import a reviewed group of local designs

`POST /api/projects/library/grouped` accepts the same upload and profile headers as `/local`. Choose one private project and one location. Each entry can have its own [credit](#per-revision-credit). A writer cannot use this route for a shared project. It does not download from a community or interpret license text.

Review names, grouping and destination **on the device**. The [browser chooser](https://prism3d.app/docs/projects/import/) uses `previewIntake` in `apps/projects/web/src/intake/placements.ts` with loose files, listed Inbox selections and locally enumerated ZIP paths. Matching stems can suggest placement within a new project, never a revision update. For an existing project supply its ID, location revision and loaded history. The check rejects stale generations, unknown models or sources, incompatible extensions and multiple updates to one logical file, even across branches. It neither authorizes nor starts a transfer.

Send multipart text field `plan` (JSON, at most 64 KiB), a file part named by each loose entry's UUID, and optionally one `.zip` part named `bundle`. Give every file a different UUID, even identical files. A ZIP entry uses `member` instead of a loose part. Match every regular member by its exact UTF-8 path. The example takes a loose STEP file and one profile from a ZIP:

```json
{
  "import_id": "754aea52-2271-474c-b472-8085b0bc0bb9",
  "location_id": "2fa06ce1-3122-4354-80db-322e81ba0933",
  "destination": {
    "type": "new",
    "title": "Bracket",
    "initial_entry_id": "4991e723-9a0a-49b9-ab4c-adb827db6ab2"
  },
  "entries": [
    {"id": "4991e723-9a0a-49b9-ab4c-adb827db6ab2", "target": {"type": "initial_model"}},
    {"id": "20978259-c8c5-420f-83e9-bfde0c0cb415", "member": "PLA/bracket.3mf", "target": {"type": "initial_model"}}
  ]
}
```

- **New:** the initial entry belongs to `initial_model` and supplies the Library presentation. Omit `title` for the usual fallback. Other files may join that model or use `{"type":"project"}` to stay unassigned.
- **Existing:** set `destination` to `{"type":"existing","project_id":"…","location_revision":"…","generation":3}` using current project details and `/files`. Use `project`, `{"type":"model","model_id":"…"}` or `{"type":"revision","parent_revision_id":"…"}`. Only the last updates a file. Choose at most one update per logical file and keep its extension. A changed generation, location or audience requires fresh review.
- **Inbox:** an entry can specify `"inbox":{"name":"Downloads","file_name":"clip.3mf","version":"…"}` instead of a loose part or `member`. Use the exact folder name and 3MF name and version returned to this profile. A plan with only Inbox entries needs no file parts. The service checks the receipt before opening the Inbox. A new import requires the listed version to still be accessible and unchanged. Credit records `method: "inbox"`, not the folder or version.
- **Files:** 1–32 designs, the same formats as `/local`. Multipart handlers stream originals to temporary storage without a fixed byte cutoff on a file or selection. Provide space for concurrent transfers, temporary files, decoded parts and editable copies. Storage capacity, proxy configuration and transfer timeouts still apply.
- **Scratch space:** On Linux and macOS, multipart uploads recheck free space on the temporary file's filesystem as they stream. Projects accounts for the selection so far and leaves room for a staged copy per transfer slot. Insufficient space returns 503 before saving. This isn't a reservation against other processes or archive expansion. Use a dedicated temporary volume (`TMPDIR`) to isolate scratch from the database and other services.
- **Archive safety:** allow 128 ZIP entries including directories, eight path components, 512 MiB total bytes unpacked and 2,048 retained 3MF parts. A 3MF inside a ZIP counts both its extracted member and decoded parts; loose and Inbox originals do not consume expansion space until decoded. Unsafe paths, normalized collisions, links, nested bundles, unselected members and invalid packages reject the group before storage. ZIP paths never become working paths.
- **Timeouts:** upload has 120 seconds. Fingerprinting and staging share a second 120-second window. A processing timeout returns 503, not the 413 used for unpacking limits. Blocking readers stop between reads on timeout or cancellation; a stalled system call holds its worker until it returns. Storage has 180 seconds per file and at most 720 seconds for the entire selection. Do not apply a single-file client timeout to a group; look up the receipt after an uncertain response.
- **Result:** 201 with `project_id` and ordered `entries` containing `id`, `file_id`, `revision_id` and, for ZIP files, `member` and `bundle_sha256`. Only member originals are retained, not the enclosing ZIP. The transaction advances the working generation once. A failure publishing the editable directory after commit does not undo the receipt.
- **Recovery:** `GET /api/projects/library/receipts/{import_id}` returns the grouped result for the importing profile with current access. The [browser receipt lookup](../../apps/projects/web/src/intake/receipt.ts) does not submit files; it checks the destination project for an existing-project import and compares entry order, IDs and ZIP member paths. A miss is not permission to transfer. An identical retry returns 200, even after the Inbox file disappears. Keep entry order, IDs, decisions, Inbox versions, filenames and bytes (including the ZIP) unchanged. Reusing a committed ID for a different selection or route returns 409. A new project or intentional second import needs a fresh ID.

### Per-revision credit

The project summary's `license` describes **only the initial revision**. Prefer supplied license text, then embedded license text, then the supplied `license_url`. Return null if none is known. The URL is display text, not a request to fetch it or a substitute for the listing URL. New snapshots capture this summary.

New working `project.json` files keep the top-level `license` text-only. Look up the URL in revision `attribution` so optional credit cannot crowd out the 4 MiB baseline. If publication stopped after writing the URL-based summary from #526 but before recording the receipt, **Retry update** can also recognize that exact document byte for byte. It never writes that variant or replaces different bytes at the same generation.

When a new project's initial file has a listing, the plan can include optional `discovery` with `title`, `snippet` and `thumbnail_url` from that search result. These are presentation fallbacks, not author or license claims. The browser omits them when the initial listing is cleared or changed. The service limits each field to 4,096 UTF-8 bytes, keeps only trusted Brave previews and includes the normalized fallback in retry identity. Old plans without this field keep the same fingerprint. An existing project keeps its presentation.

The [browser review plan](../../apps/projects/web/src/intake/review-plan.ts) validates optional credit and attaches it as `attribution` by entry ID before sending files. Omit unknown fields. Example entry:

```json
{
  "id": "20978259-c8c5-420f-83e9-bfde0c0cb415",
  "member": "PLA/bracket.3mf",
  "target": {"type": "initial_model"},
  "attribution": {
    "creator": "Designer",
    "profile_author": "Profile maker",
    "source_url": "https://example.org/bracket",
    "license": "Personal use",
    "license_url": "https://example.org/terms"
  }
}
```

Each supplied field is nonempty and at most 4,096 UTF-8 bytes, within the 64 KiB plan. URLs must be credential-free HTTP(S) addresses and are never fetched. `/files` and snapshot entries expose `attribution` with `method`, `acquired_at` (Library save time), `user` and `embedded` claims. Edits keep their own credit; exact parent and input IDs trace earlier contributions. Snapshot downloads include credit and restoration remaps the revision IDs.

License text is informational. Only authenticated access, project membership and the operation's storage and file checks govern Library actions. New clients omit `storage_basis` and `permission`. Older grouped and revision-start payloads retain their v1 retry fingerprints; declarations are not stored or enforced. The revision `/permission` endpoint is retired. Responses no longer expose `permissions`, `zip_export` or `restore` decisions. Existing private records remain in the database, not in copies, working manifests or exports.

If inline credit alone would take an editable `project.json` over 4 MiB, the compact manifest sets `attribution_source` to `revision_id` and omits **all** inline revision credit. Resolve each ID in `/files`. This does not truncate history, remove ZIP attribution or relax the size limit on the underlying working manifest.

### Start from a saved revision

`POST /api/projects/library/from-revision` starts an independent history from one exact save, even on an older branch. Send the upload and import-scope headers from `/local` and JSON (64 KiB maximum), not a file. Both projects must be private to the same writer. Use the project detail's `location_revision` and the `/files` generation for each existing project.

```json
{
  "import_id": "dd28c388-dbb0-4ee4-80aa-e344fb5fe733",
  "location_id": "2fa06ce1-3122-4354-80db-322e81ba0933",
  "source": {
    "project_id": "091bc96c-fc05-4380-ab70-37196e13d2ef",
    "revision_id": "af2e81b1-d4ac-41aa-aeed-4eb142465697",
    "location_revision": "bb018d3b-c5f5-46d8-9897-04add5604eb4",
    "generation": 3
  },
  "destination": {"type": "new", "title": "Bracket variant"}
}
```

- **New model:** replace `destination` with `{"type":"new_model","project_id":"…","location_revision":"…","generation":4,"name":"Variant"}`. This can be the source project. Use the destination's current `location_id`. Adding a model leaves the project's original presentation intact.
- **History:** the service verifies the retained original and stores it at the destination. It never substitutes a rebuilt package. The new first revision has `origin: "revision"`, no edit parent and no input links. `/files` includes `source_revision` with `project_id` and `revision_id` only for current source members. Public `attribution.source_credits` survives loss of source access. Snapshot exports omit source IDs and private evidence.
- **Recovery:** a 201 returns a [grouped receipt](#import-a-reviewed-group-of-local-designs) with one entry (`id` equals `import_id`, plus `model_id`, `file_id` and `revision_id`). Look up the receipt after a lost response. An identical retry returns 200. Changed intent, stale generation, changed binding or a newly shared project returns 409.

### Files in a saved project

`GET /api/projects/library/{id}/files` lists a member's project files and each file's revisions in save order. Each revision includes its ID, parent ID (or null), uploaded name, saver, timestamp, origin, byte count and SHA-256. Legacy imports without retained bytes have null size and digest. Library `file_count` counts logical files; the existing project listing and presentation still describe the first import.

`POST` to the same URL requires write access, `X-Prism3D-Upload: 1` and multipart `save_id` (UUID), `file` (one non-empty file) and optional `parent_revision_id`. Omitting the parent adds a file. A parent must belong to this project; the extension must match ignoring case. A successful save returns 201 with `file_id` and `revision_id`. Retrying the same save returns 200 with the same IDs. Reusing the ID for different input or moving the project during storage returns 409. Publication rechecks the project binding and writer before committing.

For a downloaded file, include one optional multipart text field `source_url` (credential-free HTTP or HTTPS, at most 4,096 UTF-8 bytes). Omit it if unknown. The supplied spelling, including the profile fragment, belongs to this revision's `attribution.user.source_url` and the retry identity. Adding, changing or removing the address on a committed save ID conflicts. New 3MF saves also retain `attribution.embedded.profile_title` when present. Neither a listing nor a profile title chooses a parent, replaces the initial project presentation or grants rights.

The existing file dialogs compare against the project's loaded history only. They compare filenames ignoring case and listing strings exactly. For a possible size match with a retained original, the browser can also compare SHA-256 locally with Web Crypto. No lookup by digest, remote fetch or upload is needed. These hints do not affect the write contract or the [reviewed intake transition](library-intake.md#transition-from-immediate-3mf-uploads).

For non-3MF files, both revision download routes return the verified bytes as `application/octet-stream` attachments with `nosniff`. An extension is only a display hint; the service does not run a parser or a slicer for those files. A `.3mf` always follows the package validation and exact-original storage path. Project moves verify every retained revision, including files not associated with a model.

### File browser and revision previews

`GET /files` includes the project's `generation` from the same repeatable-read snapshot. Working-directory status includes `location_revision`, `generation` and `files` (`id`, `revision_id`, relative `path`), taken from the current publication receipt only. Pending status returns an empty list. Match the project binding, generation and latest revision IDs before displaying any paths. A model rename can change paths without changing file or revision IDs. Never build a storage request from these display paths.

`GET /api/projects/library/{id}/revisions/{revision}/mesh` requires project membership. It returns a nonempty `application/octet-stream` sequence of triangles (three XYZ vertices each, little-endian float32 in millimeters, 36 bytes per triangle). Only the verified package relationships and model parts are read. Unsupported, unsafe or over-budget geometry returns 422, not a partial mesh. Preview limits are independent of upload/download limits.

The Projects client loads the viewer on demand; non-package previews read the existing verified original download. [Supported types and limits](../../deploy/alpha/projects-library.md#preview-a-revision) are deliberately narrower than storage support. Keep source text inert, bound raster dimensions before decoding, and never follow references to external resources.

### Models and input revisions

Under `/api/projects/library/{id}`, `GET /files` returns `models` (ID and name) with `files`. Each file has a nullable `model_id`. Each revision has a nullable `derivation`: `{"revision_ids":["…"],"tool":"FreeCAD 1.0","settings":"STEP export"}`. The IDs identify exact inputs in selection order, not file names or the latest revisions. Read access suffices to follow these links.

Writers use these JSON requests:

- `POST /models` and `PUT /models/{model}` accept `{"name":"Bracket"}`. Names are trimmed and limited to 80 characters; a case-insensitive duplicate in this project returns 409.
- `PUT /files/{file}/model` accepts `{"model_id":"…"}` to assign the whole file or `{"model_id":null}` to unassign it. Omission is an error.
- `PUT /revisions/{revision}/inputs` accepts a derivation once. An identical retry succeeds. Replacing an existing record or creating a cycle returns 409. A first annotation also returns 409 if this revision or a dependent save has already been [copied into a new history](#start-from-a-saved-revision). That copy's credit would no longer describe its sources. Save a new revision instead. The project lock serializes annotations with copy publication.

Multipart `POST /files` also accepts `model_id` for a new file and `derivation` as a JSON text field for any save. Model membership on an edit follows its file. A derivation has 1–32 distinct inputs from other files within the project. Tool and settings are optional text (120 and 1,024 characters respectively); omit `derivation` when unknown. Replaying a save compares the original submitted model and input data, not later assignments or annotations.

### Working directories

`GET /api/projects/library/{id}/working-directory` returns `directory` relative to the bound location, `location_id`, `published` (a manifest exists for this binding) and `ready` (its generation matches the latest committed change). `GET /api/projects/library/{id}/project.json` downloads the last successful document for this binding. Both require membership. The download uses the database receipt, never an external replacement. Neither GET creates files or scans for edits.

Writers can `POST {}` as JSON to `/working-directory` to prepare or retry a pending directory. The response is the updated status. A conflicting file or changed generation returns 409, unavailable storage returns 503. A current generation needs no writes. The schema-v1 manifest is limited to 4 MiB. See the [working directory guide](../../deploy/alpha/projects-library.md#work-in-an-external-editor) for the layout and `PROJECT_SUPPORT_FOLDERS`.

Commit Library changes through `working::commit` to advance the generation atomically. Projection happens after commit and uses the existing transfer limits. Storage errors here must not make an already accepted save look rejected. Test both the manifest and actual bytes on disposable RustFS and filesystem roots, including interrupted publication, conflicting paths, moves and legacy upgrades.

### External change review

Writers `POST {}` as JSON to `/api/projects/library/{id}/external-changes/scan`. A current publication is required. The result contains `generation`, `location_revision` and `changes`. Each change includes its `kind`, relative `path`, `previous_path` for a move, size, SHA-256 when settled, and available file, revision and model identifiers. A `pending` item cannot be applied.

`POST` to `/api/projects/library/{id}/external-changes/apply` with the returned `generation`, `location_revision`, and one intact `change` object. Only a `new` change accepts a separate optional `model_id`; omission or null leaves it unassigned. The response is `{file_id, revision_id}`. A stale review returns 409, a rejected upload 422, and unavailable storage 503. Both routes return 404 for a caller without write access. Re-scan after each action or an interrupted response.

The server independently enumerates and verifies the selected entry. No request path is used as a storage locator without a matching server observation. Keep S3 `ListBucket` access for the `Projects/` prefix, `GetObject` with `If-Match` and the existing conditional writes. See [working directory limits](../../deploy/alpha/projects-library.md#work-in-an-external-editor). The Chromium scenario edits the disposable Compose test drive; Rust tests use disposable RustFS, Postgres and temporary directories.

### Revision policies

`GET /api/projects/revision-policies` reads workshop settings. Append `/locations/{id}` for a storage location or use `/api/projects/library/{id}/revision-policies` for a writable project. The response is `{revision, policies}`. Each file kind maps to `{source, policy}`. `PUT` the same route with `{revision, kind, policy}`. Send explicit `null` for `policy` to reset the kind. A changed scope, inherited revision or project binding returns 409. Unknown fields, modes or out-of-range values return 422.

Example rule: `{"capture":"session","minutes":30,"retention":"last","amount":10,"presentation":"sessions"}`. Capture: `manual`, `every`, `session`, `scheduled`. Retention: `all`, `last`, `days`, `progressive`. Presentation: `individual`, `sessions`. Supply integer `minutes` (1–1440) and `amount` (1–10000) even when unused. See [revision policies](../../deploy/alpha/projects-library.md#revision-policies) for timing and retention.

`/external-changes/scan` includes `capture: null` or `{revision, paths}` for automatic policies. Submit one due `modified` change to `/external-changes/apply` with `automatic` set to this revision. A scan never saves on its own. The server repeats the scan and checks the policy again under lock. Re-scan after each accepted change.

History adds `automatic`, `pinned`, `session` (first revision number or null) and `retention` (`kept`, `protected`, `outside`). Writers send `PUT /api/projects/library/{id}/revisions/{revision}/pin` with `{"pinned":true}` or `{"pinned":false}`. Pinning does not publish a new working copy.

### Approved whole-project tiering

`Staging::tiering()` is a private Projects port on the release's managed
registry. It is not an HTTP route. The Settings integration
([#625](https://github.com/prism3d-app/prism3d/issues/625)) must supply the
authenticated profile; administering Storage alone does not grant project
access. Do not expose filenames, member identities, object IDs or other
projects' usage in a workshop-wide report.

- A writer calls `approve` with the observed project binding revision, prior
  assignment (or `None`) and exact saved Storage policy version. After a lost
  approval reply, compare `assignment` with `status`. If Storage accepted the
  approval but Projects has no matching receipt, withdraw that assignment or
  approve again using it as the prior selection **only if the move is wanted**.
  Neither store's record alone authorizes a move.
- After an interrupted withdrawal, if Storage reports no assignment but
  `status` still names the withdrawn operation, retry `withdraw` with that
  exact saved assignment to clear its journal and holds. If both are absent,
  withdrawal is complete. A replacement is a separate decision: do not
  withdraw it or grant a new approval to finish the old withdrawal.
- `preview` estimates a fresh copy of every distinct original and decoded
  package part across retained revisions, even when another project shares
  the source. The age clock starts at the newest retained save. A capacity
  rule uses the source's remaining admission budget. Thresholds include
  equality. A default change or a policy without a transition never moves
  existing files.
- The supervised worker waits ten seconds before its first attempt and
  starts the next wait only after `run_once` finishes. It rotates past blocked
  projects. `run_once` returns `Stay`, `Switched`, or
  `Blocked` with a step and a Storage error. `status` records the assignment
  revision (also the operation ID), admitted destination, blocked step and
  committed switch. A preview neither reserves capacity nor promises a move.
- At **Selection** or **Preview**, check writer access, member and revision
  changes, pins, snapshots, production holds, source binding and policy.
  Changes require fresh approval. At **Copy** or **Switch**, restore the
  original destination and check its integrity and capacity. An admitted
  retry uses the same publication receipts rather than requiring free space
  for a second full copy. Withdraw the assignment to abandon it. Projects
  protects pending destination digests from cleanup across restarts.

Manual and automatic moves use the same [verified copy and switch](../../apps/projects/service/src/library/moves.rs).
The project stays at the source until the final transaction rechecks the
selection, locks the exact policy and assignment and records the switch.
After commit there is no fallback to stale source bytes. Normal reference
accounting still protects shared inputs, and Storage pins keep their original
versions. A switch does not grant physical deletion rights.

For the release scenario, run `PROJECTS_TEST_ENGINE=sqlite cargo test --locked -p project-service --test library -- tiering::`
and repeat with `PROJECTS_TEST_ENGINE=postgres`. The fixtures exercise files
and RustFS without a live workshop. For installed acceptance under
[#478](https://github.com/prism3d-app/prism3d/issues/478), approve a project
with shared parts and pinned history, cross the threshold, interrupt the
copy, restart, and verify one binding change, unchanged history, readable
originals and no duplicate charges. Repeat with a withdrawn policy and
confirm the project stays at the source.

### Referenced storage usage

Project members can read `GET /api/projects/library/{id}/usage`. The response includes `location_id`, the working `generation` and `project` totals across **all** saved revisions. `GET /api/projects/library/{id}/revisions/{revision}/usage` also returns `revision` totals for that save and `branch` totals from that save back through its edit parents. Select a tip from `/files` for a complete branch. Derived inputs, copied origins and siblings are not edit parents. Unknown or inaccessible projects and unrelated revisions return `404`.

Each set of totals contains:

- `blob_count`: distinct immutable objects. Exact originals and 3MF parts share one namespace. Repeated paths with identical content count once. A legacy package contributes its parts but no invented original ZIP.
- `payload_bytes`: sum of those objects' sizes before storage gzip compression. An original ZIP contributes its exact archive length; a part contributes its decoded length. This is not disk usage, a bucket bill or the **Latest files** figure.
- `shared_bytes`: the subset of `payload_bytes` referenced by two or more distinct revisions in this project. A part repeated within one revision alone is not shared. A branch can include shared ancestors, so never add branch totals to compute a project total.

For example, saves of 10, 20 and 10 bytes where the last repeats the first contribute 2 blobs, 30 payload bytes and 10 shared bytes. Another project's copy or a private upload never changes these member-facing figures.

`project_service::accounting::location` is a trusted Projects operation, **not an HTTP route**. It counts each digest once across all current revisions and standalone artifacts at one managed location. Here sharing means two or more of those records reference the object. A move changes the location responsible for the revisions; it does not erase old physical copies.

Both calculations read a consistent database snapshot and verify package manifests. They work offline and exclude working directories, uncommitted uploads and leftover objects. Pins, snapshots and production holds protect existing records without charging their bytes again. Neither `payload_bytes - shared_bytes` nor any usage report measures reclaimable space or authorizes deletion. See [production reference protection](#production-reference-protection).

### Preview removal without deleting anything

`project_service::accounting::preview(pool, profile, target)` answers a hypothetical question inside Projects: which selected payloads would lose their last committed reference? It is **not a browser API**. Never return these counts to members: a change could reveal that another profile saved identical bytes. Use [referenced storage usage](#referenced-storage-usage) for member reports.

- `Removal::Branch` requires a writer and a current non-root tip in the specified project. Unlike branch usage, this selects only edits back to, but **not including**, the nearest fork or original. A sibling keeps its full ancestry. With no fork, the original still remains.
- `Removal::Project` considers all saved revisions. It requires write access and reports a blocker if another member remains.
- `Removal::Artifact` requires the submitting profile and selects the entire standalone file, not one plate.

`Preview::Blocked` lists reasons, not identities. Pins, snapshot entries, surviving dependents (including copied origins), artifact attachments, outstanding production references and recorded prints block the selection as a whole. Links between two selected revisions do not by themselves block removing both.

Otherwise `Preview::Impact` partitions the selected objects at the current managed location. `still_referenced` has at least one surviving revision or artifact. `last_reference` has none. Each digest counts once, even when several selected revisions use it. `shared_bytes` in either total describes sharing **before** removal.

The preview neither authorizes deletion nor predicts freed disk space. It does not alter files, receipts, memberships, holds or history. A move, new reference or late print record can invalidate the result. A future removal must recheck access, retention and reachability under write coordination, account for in-flight transfers and preserve retry and late-event handling. Do not pass the preview to a cleanup worker.

### Production reference protection

Only the submitting profile can `GET /api/projects/artifacts/{id}/pin` for `{"pinned":false,"protected":true}` or `PUT` the same path with `{"pinned":true}` or `{"pinned":false}`. The write returns the pin value. A pin, an attachment to a revision or an outstanding production reference protects the artifact. The response never identifies another project, job or submitter. Unpinning does not cancel work.

`project_service::retention::Reference` is the storage-side Rust interface inside Projects. It is not a browser endpoint or a grant to write Projects tables from another service. The [private staging adapter](#direct-printing-moonraker-transfer) prepares pending artifact references, reads protected originals and can mark the execution live or uncertain. It cannot release holds. Nothing in this interface authorizes a start or verifies machine compatibility.

For a numbered plate in a sliced 3MF, use `Target::ArtifactPlate` for a private upload or `Target::RevisionPlate` for an exact [Library attachment](#attach-a-staged-artifact-to-an-existing-project). Use the inspected `number`, not the position in `plates`. Projects checks that number on acquisition and start. An edit does not inherit its parent's inspection. `Target::Artifact` and `Target::Revision` retain a whole input, not a selected plate. Existing holds stay unnumbered. Upgrade all Projects writers together before using numbered holds.

For example, plates 2 and 7 share one original ZIP. Give each request and each execution its own reference ID. A replacement for plate 2 takes a fresh hold before the previous one is released. Plate 7 remains protected even if its printer disconnects and Projects restarts. Every transition must name the same input and plate, including a late print record. The private `/gcode` transfer still accepts only loose G-code.

- **Acquire:** Give each pending request and each independent execution a distinct stable UUID. Bind it to the submitting profile and an exact project/revision pair with a retained original, or a private artifact ID. Acquiring checks write access or ownership. A retry returns the current state, not a new hold. A changed target conflicts. Never identify a target by hash, name, location or “latest”.
- **Handoff:** Acquire the next hold before releasing the previous one. `Start` rechecks access and marks a pending hold live before dispatch. `Uncertain` keeps a live hold through a timeout, disconnect or restart. Neither a network error nor membership revocation releases storage.
- **Release:** `Cancel` releases only the named pending hold. After a live or uncertain attempt, use `Reconciled` only when its outcome is known and no history protection is required. `PrintRecorded` makes protection permanent even if delivered late or twice. Reconciliation can finish after revocation without restoring download rights. Released IDs cannot be reused.

The Library preview follows holds, pins and recorded inputs through edit parents and input dependencies. Snapshots retain their frozen selections and dependencies independently. A move preserves revision IDs. These are logical references, not a count of reclaimable blobs. Identical bytes do not share permissions or pins.

Incomplete uploads publish no artifact. Committed standalone uploads follow [upload retention](#upload-retention-and-recovery), which ends access first. [Cleanup](#removing-unused-files) then deletes only bytes that no record at that location uses. A released reference, a false `protected` value, a `removed` upload or an `outside` preview is never permission to delete bytes by itself. See [ADR 0023](../adr/0023-project-app.md#standalone-artifacts-and-print-retention).

### Project snapshots

Under `/api/projects/library/{id}/snapshots`, members can `GET` the list (`snapshots`, newest first), `GET /{snapshot}` for the frozen project, `models`, selected `files` and historical `dependencies`, and `GET /{snapshot}/download` for an attachment. Each entry has a logical file `id` and a distinct `revision_id`. Compare two details, or a detail and `/files`, by logical ID. Downloads use the current location, not a stored drive path.

Writers send JSON:

- `POST` with `{"request_id":"…","generation":7,"name":"Test fit","description":null,"release":false}`. Use the generation from `/files`. A stale generation or case-insensitive name collision returns 409. Names are 1–100 characters and notes at most 2,000.
- `PUT /{snapshot}/release` with `{}` marks the snapshot without recapturing. It is idempotent and cannot unmark.
- `POST /{snapshot}/restore` with `{"request_id":"…","location_revision":"…","title":"Fit experiments"}` returns `{"project_id":"…"}`. Use the current source project's location revision, not a snapshot generation. A stale binding returns 409. Titles are 1–160 characters. The new project has fresh IDs and publishes through the normal working-directory flow.

Both POSTs return 201, or 200 for a matching retry. Use a fresh UUID per intent, reuse it after a lost response, and never change the payload on retry. Reusing a committed request ID with different parameters returns 409. Snapshot writes do not advance the source project's generation.

### My Designs

`/api/projects/designs` belongs to the current profile, not the members of a project. The existing Projects session gate applies even in an open workshop. Responses are private and non-cacheable. Send JSON (up to 32 KiB) without an owner or profile field.

`GET` returns `{"scope":"…","revision":"…","items":[…]}` in manual order. The empty list before the first save uses the nil revision UUID. Each item has `id`, `status` (`active`, `set_aside` or `completed`), `details` and `target`. Filter the returned order by status; do not sort by priority. This revision covers personal edits, **not** changes in Library access. Read again before resuming work and discard the old list on profile changes.

Workspace sends the returned `scope` (the current profile UUID) as `X-Prism3D-Design-Scope` on further pages and writes. It is a precondition, never authentication. Missing headers remain compatible with older clients; a mismatched, malformed or duplicate header returns 412. This prevents an open draft from being saved under a different session, even when both profiles have empty lists. The session still determines ownership. Deploy the service and Projects frontend together.

Each read returns up to 100 items. If the response includes `next`, request the following page with `?after={next}&revision={revision}`. On 409 the cursor is no longer valid; restart at the first page rather than combining different versions.

`POST` appends an active item. For example:

```json
{
  "request_id": "224389c0-ebef-480b-a98d-7273e3290fac",
  "details": { "title": "Try a thicker hinge", "stage": "design", "material": "PETG" }
}
```

Use a fresh request UUID per experiment, even when two experiments use the same revision. Expect `201 {"id":"…"}` or `200` with the same ID on a matching retry. A retry never overwrites later edits. Reusing the ID for different content or after removing the item returns 409.

- `details` requires a title (1–200 characters). Optional fields are `notes` (4,000 characters), `printer_type` and `material` (120 each), and `source_url` (HTTP or HTTPS without credentials, up to 4,096 bytes). The service saves the link without fetching it. Preferences are text, not assignments or reservations.
- `stage` defaults to `idea`. Choose `idea`, `design`, `preparing`, `testing` or `ready` in any sequence. `priority` is `low`, `normal` (default) or `high`. Neither changes status or order.
- Optional `target` is `null` or `{"project_id":"…"}` with at most one additional `model_id`, `revision_id` or `snapshot_id` in that project. Read access suffices. No file is copied, pinned or advanced to a newer save. If access or the target disappears, the entire target becomes `{"unavailable":true}`; the person's own details remain theirs.

`PUT` accepts `{"revision":"…","change":{"action":"set_aside","id":"…"}}` with the current list revision and the item's ID. Success returns `{"revision":"…"}`. Refresh after a write. On 409, reload instead of overwriting a concurrent change or repeating an invalid transition.

| Action | Effect |
| --- | --- |
| `edit` | Send the changed fields in `details`. Omitted fields stay unchanged. Clear notes, a URL or preferences with `null`. |
| `link` | Replace `target` with an accessible reference, or send explicit `null` to detach. |
| `move` | Place an active item before another active item's UUID in `before`, or last with `before: null`. Inactive items keep their slots. |
| `set_aside` / `resume` | Move between active and set aside. |
| `complete` / `reopen` | Move between active and completed. |
| `remove` | Delete the personal item, never its Library content. |

Unknown or other profiles' item IDs and inaccessible links return 404 against the current list. Resuming or reopening an unavailable link also returns 404. The owner can still detach it or remove the item. No operation changes a production request or starts a printer.

The Library handoff opens `/workspace?add={project_id}`. This preselects a project, never submits a request. Workspace reads available references under the current session and writes only on confirmation. Personal titles and notes are not part of the address or browser history.

**Open project** uses `/library/{project_id}` with `#model-{id}`, `#revision-{id}` or `#snapshot-{id}` when applicable. Resolve the exact ID against fresh Library data, not a name or list position. The linked revision number comes from save order, while a snapshot's selection comes from its captured entries, not its dependencies. Unavailable references must not expose previous labels or fall back to another save.

## Prusa account (experimental)

[Prusa Connect](https://github.com/prism3d-app/prism3d/issues/55) is available by default to signed-in profiles. Compose provides a persistent `PRISM3D_SETTINGS_KEY_FILE` and sets `PRISM3D_PUBLIC_URL` to the browser origin for localhost. Other deployments need a stable settings key and the exact browser origin. Neither startup nor loading Settings contacts Prusa. Registration happens only when someone chooses to sign in on Prusa’s site. Do not publish callback query strings, request bodies or authorization headers in logs. The callback is a browser redirect, not a reason to expose the workshop to the Internet.

Named Prusa connections are **private to your profile**. Only the signed-in owner can list, use, test, replace or disconnect them. An open workshop does not extend that access to guests. Two people may independently connect the same Prusa account or use the same nickname. Each completes a separate consent flow; only the public OAuth client registration is shared. Removing a profile deletes its pending sign-in and grants, not another person's connections or shared local printers.

The [Prusa MCP issuer](https://mcp.prusa3d.com/.well-known/oauth-authorization-server) supports public client registration, S256 PKCE and refresh. A grant is for the [MCP resource](https://mcp.prusa3d.com/.well-known/oauth-protected-resource/mcp), not workshop sign-in or direct access to the Connect or Printables APIs. The backend checks the tool catalogue and calls `auth_me` before discovery. It uses a profile-specific digest of the stable Prusa ID to prevent duplicate connections and detect identity changes during renewal. It does not store the returned name or email. A verified identity neither enrolls a printer nor verifies personal Printables access. PrusaLink is independent.

Under `/api/connected-accounts/prusa`, every request requires a signed-in profile even when the workshop is open. POSTs require same-origin JSON. Use the `revision` from the latest GET; a conflict requires a fresh read.

| Request | Behaviour |
| --- | --- |
| `GET` | Returns `enabled` and the current profile's `connections`, with connection ID, display name, status, revision, last successful check and independent verification flags for each. No provider identity, digest or credential is returned. |
| `POST /connect` | Send `{name, return_to}` with `general`, `library` or `printers`. Include both `id` and `revision` to replace one of your connections. Use a name of 1–60 characters, distinct within your profile regardless of case. Register once per callback address, then navigate to `authorization_url`. |
| `GET /callback` | The provider returns here with `state`, `iss` and `code` or an error. Only the initiating profile's latest attempt can finish, once, within ten minutes. A stale, duplicate or failed replacement leaves the saved connection intact. Success returns the opaque Prism3D connection ID as `prusa_id` so Settings can discover printers on just that connection. |
| `POST /cancel` | Send `{state}` from the pending authorization URL. Cancel only that attempt, including an exchange in flight. |
| `POST /test` | Send `{id, revision}`. Renew expired access if possible and check that the Prusa identity still matches. A provider outage or throttle is not a revocation. |
| `POST /printers` | Send `{id, revision}` after sign-in or on an explicit check. Verify the current account, then call `printer_list` with default arguments. Return up to 100 printers from the first page, mark known matches, flag known truncation and omit serial numbers, files and job details. Discovery never adds a printer. |
| `POST /test-printers` | Include `printers`, a nonempty list of distinct `{id, organization_id}` pairs. Look them up on a fresh list and call `printer_get` only for listed selections. Each result is `passed`, `offline`, `unavailable` or `already_added`. Only an online, identity-matched detail passes. Each pass includes an opaque `proof` valid for 15 minutes, bound to the profile, connection revision, printer, organization and hardware evidence. |
| `POST /enroll` | Include `printers` as above, each with its test `proof`, a `name` and optional `location`. Recheck every selection using the current grant, then save the entire confirmed set or none. A conflict, including changed hardware, requires another review, not an automatic retry. |
| `POST /disconnect` | Send `{id, revision}`. Remove only your selected grant and cancel its pending replacement, even when the settings key is unavailable. This removes local access; manage provider-side access at Prusa. |

The workshop settings key seals pending consent to the initiating profile and attempt. It separately seals each grant to its owning profile, connection ID, revision, provider identity digest and client registration. Back up the key separately from the owner databases. Replacing a lost key with `PRISM3D_SETTINGS_KEY_REPLACE=true` removes all profiles' Prusa connections as well as unreadable AI provider keys. No token is shared with Projects or a search provider.

An isolated live check confirmed public registration with an HTTP loopback callback, issuer verification and issuance of access and refresh tokens. With `basic_info` alone, `initialize` returned HTTP 401. With `basic_info openid` in both registration and consent, matching Prusa's `WWW-Authenticate` challenge, MCP negotiated `2025-11-25` and `tools/list` returned 57 names.

A separate, authorized read-only check used one grant for all five calls below. Each returned data. These are selected nonempty fields from one sample, not a required schema. The check retained no credentials or response values. The Printables calls were confined to this check.

| Tool | What the check established |
| --- | --- |
| `auth_me` | Account ID, full name and email were available. This is a Prusa identity, not proof of a personal Printables library. |
| `printer_list` | Returned selectable items with printer and organization IDs, name, model, online flag and state. |
| `printer_get` | A listed printer ID resolved to basic status, firmware and serial number. A later read-only check during a print also returned nozzle diameter, nozzle and bed temperatures and targets, progress in percent, seconds remaining and estimated finish. This does not establish a supported polling cadence. |
| `printables_search_models` | A keyword search returned a total and selectable models with IDs, titles, authors, categories, ratings, likes and download counts. |
| `printables_get_model` | A search result ID resolved to a summary, description, tags, image URL, license and file metadata. No image or model file was fetched. |

**Personal printer status.** `GET /api/printers/prusa-connect` reads only the current profile's saved readings from the Machines database, never Prusa or a camera. Each opaque `id` identifies a binding, not a shared printer. POST `{id, account_id, revision}` to `/api/printers/prusa-connect/refresh` to perform a manual check or `/api/printers/prusa-connect/remove` to forget the binding. Retire an absent binding only when a matching total or explicit `has_more: false` establishes a complete list with no conflicting pagination indicators. A partial or unmarked page, timeout or throttle is not proof of removal.

Token rotation and local persistence are not one transaction. If the service stops after Prusa invalidates a token but before its replacement is saved, the owner may need to reconnect. The same identity retains printer names and locations, hidden until the new grant confirms access to each printer. A different identity must select its own printers. Disconnect and profile deletion cascade to that owner's bindings. The connector enforces HTTPS even for loopback test issuers, which have isolated test certificates.

Enrollment and successful refreshes replace the snapshot's optional `telemetry` with allowlisted readings from verified `printer_get` details. Older snapshots have no readings until refreshed. Do not store the raw response, provider job ID or dialog content. Job estimates describe the last check, not a countdown from page load. A failed check does not advance the timestamp.

The Printers screen combines authorized snapshots with local printers only for display. Counts, groups and filters use the last checked state; an unrecognized status appears in All without inventing an idle reading. `POST /api/printers/prusa-connect/edit` accepts `{id, account_id, revision, name, location}`. Use `null` to clear the location. This updates the signed-in profile's labels without calling Prusa or changing the check time.

**Private camera snapshots.** `POST /api/printers/prusa-connect/snapshot` accepts `{id, account_id, revision}` from the signed-in owner's private fleet. A request checks the account, current printer listing and matching detail before asking for a single picture. It rechecks access before returning a non-cacheable JPEG with `X-Prusa-Captured-At` and `X-Prusa-Age-Seconds`. Neither the image nor the camera ID is stored. Opening the fleet, polling telemetry and losing a live feed never trigger this call. The private printer's `cloud_snapshots` flag defaults to true; set it to false via `/api/printers/prusa-connect/edit` to block the action independently of the local video settings.

**Buddy3D video.** The camera is a separate LAN device, not a Prusa MCP tool. The owner with equipment administration rights can include `buddy_camera` in the edit: a private IPv4 address sets the source, `null` removes it and omission keeps it. The server builds `rtsp://<address>/live` (unencrypted TCP port 554). No camera credentials, arbitrary port, hostname or path are accepted. Use a trusted LAN. The private routes `/api/printers/prusa-connect/{id}/camera/{camera_id}/stream` and `/snapshot` relay H.264 and JPEG respectively. Neither the binding ID nor the camera ID authorizes a request. These feeds follow camera display preferences independently of cloud status, never switch a light and do not participate in shared media or job recording.

**Local and cloud connections.** The shared printer service still owns all local sessions. Compare only hardware digests from provider evidence and authenticated PrusaLink info, not names or caller-entered serials. The private list reports `local_id` and `local_revision` only for an unambiguous match. Pair with the matching workshop `connection_revision` for presentation; use the original workshop printer for history, commands and accounting. Never put a personal snapshot or private camera in workshop events, queries, controls or job recording. Removing one connection does not remove the other.

For an existing local printer, a passing `/test-printers` result includes `local_id` and `local_name` when matched. Return `local_id` on `/enroll` only after review. The proof covers the local ID, name and revision as well as the hardware. For an existing personal printer, `POST /api/printers/prusa-connect/add-local` accepts `{id, account_id, revision, name, location, model, address, token, share_with_workshop: true}`. The owning admin must supply separate workshop labels. Probe outside the transaction and recheck authorization before creating a normal PrusaLink session (201) or reusing a verified existing printer unchanged (200). Neither route copies private settings to the workshop.

The add-local path saves the PrusaLink Digest username (`maker`). Named connections never send `X-Api-Key` over HTTP, including the first probe and subsequent session requests. HTTPS permits the header with normal certificate validation. Existing standalone connections without a username retain their previous API-key behavior. Only the fresh setup probe can seed a live session with hardware evidence. During an outage keep the last match for cloud fallback; after transport recovery require authenticated hardware evidence again before treating that local printer as a match.

Run `cargo test -p prism3d --lib prusa::`, `cargo test -p prism3d --test prusa_accounts` and `cargo test -p prism3d --test prusalink` against loopback fixtures and disposable Postgres. Private hostname callbacks, live token renewal and the enrollment flow against live accounts remain unverified.

**Viewer-driven updates.** The visible fleet sends same-origin `POST /api/printers/prusa-connect/poll` with `{account_id, revision}` for accounts needing cloud readings. No unattended worker runs. Machines checks local health, due times and the account lease across viewers. A 204 may mean no work was due. A new local outage can trigger a prompt check; otherwise allow 30 seconds for printing, 60 for paused or attention states, five minutes for idle or unknown, ten minutes for offline.

Check up to four due bindings, oldest first. When any printer on the account needs fallback, publish that batch before attempting optional supplements in a separate check. This prevents a throttled supplement from discarding a fallback result. Provider backoff still applies to the whole account, including a new outage during `Retry-After`.

With a healthy local match, the private list signals `supplement_due` only when a check can start. Missing heater readings or targets and missing active job progress or remaining time follow local state (30 seconds printing, 60 seconds paused, five minutes otherwise). With complete readings, check metadata at most once a day. Only fill missing fields on the owning profile’s display. Keep local zeroes and use dynamic readings only from a fresh, compatible state, not a check before the current job started. Never add cloud samples to graphs, controls or accounting. See migrations `0049_prusa_poll.sql` and `0051_prusa_supplements.sql`, and `tests/prusa_accounts/{poll,supplements}.rs`.

`checked_at` is the last successful sync time, not proof of which local job the provider saw. Compare `observed_at` (the database time before contacting the provider) with the local job start, pause, resume or end. If that evidence is missing or predates the transition, only hardware metadata can supplement the local card.

These are Prism3D scheduling choices, not provider guarantees. The [MCP terms](https://www.prusa3d.com/p/prusa-mcp/prusa-mcp-terms-and-conditions-2026-11-01/) §5.4 say not to rely on the service for monitoring dangerous states. §§6.1–6.2 prohibit artificial query volume, overloading the service, bypassing rate limits and building competing or derivative services. They do not specify a polling interval. Confirm permitted use before rollout. A snapshot is not an alarm or a safety signal.

For discovery failures, enable `prism3d::prusa::discovery=debug` in `RUST_LOG` to identify the request stage, HTTP status, negotiated version and empty stream primers. Do not log provider responses or session headers.

## Shared external cameras

On shared printer add/edit, `camera` sets a manual primary URL. `camera_kind` is `auto` (default for a new address), `mjpeg` or `snapshot`. The latter two apply only to HTTP(S). Auto recognizes JPEG suffixes, `/snapshot` and `action=snapshot`, including queries hidden from the browser. `snapshot_url` supplies an optional separate JPEG source. Omit unchanged fields; `forget_snapshot_url: true` clears the separate endpoint. Replacing the primary, switching sources or forgetting a camera drops its previous still endpoint. Do not supply a secondary with a snapshot-only primary or Disabled. The admin-only `camera_config` describes the saved override, not the effective stream. It contains at most the origin of the separate endpoint.

`/camera/snapshot` and finish photos use the explicit still endpoint in preference to any stream. Without a stream it also supplies the viewer. JPEG cameras share one reader per target and format through `/camera/mjpeg`, with no linger after the last viewer leaves. The reader accepts a single `image/jpeg` per request, at most 8 MiB and 4096 pixels per side, and re-encodes the pixels without metadata. It waits at least one second between request starts. This is separate from the on-demand, profile-only Prusa Connect photo.

`camera.revision` and `camera.still_revision` let viewers discard old frames without seeing the URL. Changing only the separate snapshot address does not restart video. A finish photo is published only if its saved camera selection is still current when the job completes. The admin editor uses `camera_config.auto_snapshot` to warn when switching back to Auto would remove a separate still URL.

Manual cameras must resolve entirely to allowed addresses. The relay rejects loopback, link-local, multicast and known metadata targets, pins the chosen address for the session, and uses neither redirects nor environment proxies for HTTP(S). Existing manual cameras on disallowed addresses need a reachable LAN address. See [shared camera setup](../../deploy/alpha/discover.md#shared-camera-and-snapshot-urls).

## Camera checks and rotation

`POST /api/printers/camera/test` is admin-only. Submit exactly one `source`: `url` with `camera` and optional `camera_kind`, `usb` with `usb_id`, or a printer-backed choice with `printer_id`. The latter are `saved` (the viewing source, optionally testing a new `camera_kind` for a saved manual URL), `snapshot` (the separate still only), `discovered` (optional `uid`, otherwise Automatic), and `builtin` (the saved Bambu connection). The test doesn't save the draft or accept a printer password. It checks the chosen transport, not a different fallback.

The relay waits up to ten seconds for a new frame, sharing any existing reader. A test-only reader stops when its last viewer leaves. Success returns `kind`, `width`, `height`, `bytes` (the JPEG representation) and `elapsed_ms`, never pixels. A missing selection returns 404, invalid input 422 and a failed check 502 with an `error` code. Bambu checks include `port`; connection refusal (`liveview`) differs from an open port with no usable picture (`no_frame`) and an unverified printer (`certificate`). A new `camera_choices.revision` invalidates a discovery test even when the same UID is still listed and the saved feed is a manual URL.

Machines stores `camera_rotation` on the shared printer. Add/edit accepts numeric `0`, `90`, `180` or `270`; omit to preserve, or send `null` to clear. Viewers receive an explicit angle independently of the camera's own orientation and revisions. Rotation only changes presentation. See [testing and rotating a camera](../../deploy/alpha/discover.md#test-and-rotate-a-shared-camera).

## Advisory plate checks

The [plate check](../../deploy/alpha/discover.md#check-a-build-plate) at `/plate-check/{id}` and `GET` and `POST /api/printers/{id}/plate-check` require a workshop Admin. `GET` returns the shared printer name, calibration revision, clockwise outline (normalized coordinates in the rotated view) and reference JPEGs as data URLs. It does not open a camera.

Send JSON with `revision` and `action`:

- `preview` waits for a newly published frame from the configured still source. Its `token` identifies that exact photo for `add`. Only the latest preview per printer is available, in memory for five minutes at most (16 previews across the workshop). Another preview, a calibration edit or a restart can invalidate it sooner.
- `add` needs `token`, `confirmed: true`, `name` (1–40 characters) and `area` (four `[x,y]` pairs). `area` alone updates the outline; `remove` needs the reference `id`. Machines serializes calibration writes per printer. The API accepts up to five references per printer, each re-encoded at up to 960 pixels on its longest side and limited to 1 MiB. Changing the address, serial, model, still revision or effective rotation resets calibration. Deleting the printer cascades to the photos.
- `check` compares a new image against compatible references. Inside the selected region on a 160 × 100 grid, the comparison compensates for a median brightness shift, counts clustered differences and uses the smallest changed fraction, breaking ties by total color distance. Eight clustered cells or more than 0.2% flags a possible obstruction; above 24% it reports an unreliable view. Lighting, contrast and aspect ratio can also prevent a comparison. These are heuristic thresholds, not a safety rating. No manual check image or verdict is persisted.

Camera work runs outside the database transaction. For JPEGs the relay waits for a poll or frame read begun after the request; for H.264 it waits for a newly published key frame. Neither can detect a camera repeating a frozen image. Access and calibration are rechecked before returning pixels. A missing frame returns 502, concurrent edits or expired previews return 409, and an unusable reference or missing calibration for a check returns 422. No comparison writes `plate_cleared` or a Production bed review.

### Automatic plate advisories

Automatic checks are off by default, even for a calibrated printer. The Admin plate-check response includes `trigger` (`review` for Snapmaker U1, `preparation` for Bambu, otherwise `null`) and `pre_print_enabled`. POST `{"action":"automatic","enabled":true,"revision":"<current revision>"}` to the same endpoint after saving an area and reference. The last reference removal or a reset of the camera calibration also disables automation.

The [U1 review](#u1-bed-clearance-after-transfer) receives only the outcome. For Bambu, the printer session snapshots consent at job opening. The first accepted preparation step at layer zero consumes that opportunity. A later layer, a pause, an outage or a restored job cannot trigger a catch-up check. A worker uses the same bounded capture and comparison as a manual check without holding up the control inbox. Only the transient `preparation_result` appears on the Admin printer list and event stream: `checking`, `match`, `change`, `lighting`, `proportions`, `alignment` or `unavailable`. It is discarded when preparation ends, the calibration or binding changes, or the session registry restarts. Neither path stores a check image, creates a history entry for the comparison or sends a machine command.

## Timelapses

The [timelapse gallery](../../deploy/alpha/discover.md#record-and-edit-timelapses) at `/timelapses` and the API under `/api/printers/timelapses` are Admin-only. Machines owns the per-printer mode, job-linked clips, temporary layer frames and pending edits. These are job records, not Library revisions or standalone sliced artifacts. The Workshop defaults to inline MP4s (`blob` on SQLite, `bytea` on PostgreSQL). The [managed timelapse option](../../deploy/alpha/deployment.md#managed-timelapses) without Projects supplies the [Storage object port](storage-objects-v1.md) and retains verified references instead.

`GET` returns printer modes and recording metadata. `PUT /settings` applies a batch of `{id, expected, mode}` choices in `printers`, checking the previous modes under lock. The next observed job takes its own snapshot of that choice, camera revision and rotation. This is independent of the print-history recording threshold. A paused printer, duplicate layer or replayed job report does not take another picture. A layer capture joins the shared relay for a new JPEG or independently decodable H.264 picture. At most one picture per printer is pending. A camera change never substitutes a different device mid-print. Layer limits are 8 MiB per JPEG, 10,000 frames and 512 MiB per job.

For Bambu native capture, the service does **not** issue a print command or enable recording. It snapshots `/timelapse` via serial-verified implicit FTPS using MLSD (Unix LIST fallback), then looks for new AVI or MP4 files after the job ends. Automatic association requires an uninterrupted matching terminal report, baseline, two stable listings and a single dated candidate in the job window. Otherwise review is required for plausible candidates. `POST /{id}/attach` accepts a server-issued `choice_id`, never a remote path. The worker rechecks the file and printer binding before accepting the download.

`GET /{id}/video` supports byte ranges and `download=true`. `POST /{id}/render` requires `X-Prism3D-Timelapse: 1` and `X-Prism3D-Timelapse-Revision` matching the viewed version. Multipart fields: `start`, `end` (seconds), `speed`, `volume`, `replace` and optional `music`. `POST /{id}/cancel` takes the exact `render_id`. `POST /{id}/retry` takes `{}` for failed captures. `DELETE /{id}` removes an inactive clip and its inputs.

Playback and editing use the same revision-checked reader. A render claims its clip and render ID together, then reads the selected video into its private workspace in chunks of at most 512 KiB, outside the claim transaction. Inline reads reject a changed revision. An admitted Storage reader stays on its immutable version through a replacement. Neither reader accepts a truncated stream.

The single printer-service replica runs one encoder separately from native discovery. Processing and queued/running edits resume from the database after restart. FFmpeg and FFprobe use private temporary files and restricted input formats. Outputs are H.264 MP4 with optional AAC; the job is bounded to ten minutes of processing and 128 MiB of output. An edit publishes only if it can consume the same pending render ID inside the commit. Failed and canceled edits leave the source intact.

### Managed clip transition

Machines migration 3 adds a nullable link, a write journal and the binding to one
Storage lineage and contract version. Applying it does not move any recordings.
The Workshop constructs `ClipStorage::from_registry` from its one trusted
registry (`ClipStorage::new` still supports byte-only ports), then passes it to
`Runtime::initialize_with_storage`. Once bound, omitting the port or using an
unrelated history fails startup. Do not initialize a second catalog or point
the Workshop process at the separate Projects process's private storage.

For an explicit transition, back up both histories and stop all users of the
Machines database. With exclusive access and the intended registry, run
`ClipStorage::migrate_inline` before starting the runtime. Binding takes
effect even if copying fails. Each eligible clip commits separately. The
migration skips pending renders and leaves the inline bytes in place until
the exact original, revision and eligibility match at commit. Retry with
the same histories after restoring availability; already linked clips are
skipped. The Workshop exposes this through the offline `prism3d migrate-clips`
command, not an HTTP route or a startup scan.

New captures, imports, copies and replacements journal the selected location,
length, SHA-256 and write ID before I/O. A retry cannot retarget the write.
Storage publication and a live read check precede the Machines transaction
that links the object. Equal payloads are not aliases.

Migration 4 records retirement in the same transaction as a deletion (including
a job cascade), replacement, failed edit or cancellation. Successful edits link
their receipt before consuming the render. Failed capture inputs remain available
for retry. The worker replays committed decisions independently of encoding:
check the original reservation, abandon unpublished work or persist and release
the exact publication. The write UUID doubles as the key in the separate release
namespace. Unknown or inconsistent receipts remain pending. Existing orphan rows
are not automatically retired. Storage protects admitted readers; Machines never
unlinks files or authorizes physical reclamation.

Machines migration 5 adds a placement journal to each media intent. An
authorized in-process configuration adapter can select a versioned policy
with `select_clip_policy` or withdraw the exact assignment. This is not an
HTTP endpoint or a Settings screen. With no assignment, nothing moves.
The link transaction for a new capture, import or edit records the assignment,
finalization instant and fresh transfer ID. Existing links and offline
conversions are never enrolled by a default change.

The release supervises the [Storage worker](../../storage/service/README.md#running-an-owners-tiering-worker)
separately from encoding. Machines selects only ready, linked, non-retiring
versions, checks the same intent before copying and switching, and keeps
logical release from racing the move permit. A blocked transfer keeps its
original ID and records the failed step and reason. Other intents still get
a turn. A switched receipt can be acknowledged after restart without either
backend. An Admin edit invalidates the old assignment; it never redirects an
existing intent. The worker does not request physical deletion.

## Streaming overlays

The [OBS builder](../../deploy/alpha/discover.md#share-a-printer-with-obs) at `/settings?category=printers&view=overlays` uses the existing shared printer list and camera player for preview. `GET/POST /api/printers/overlay-tokens` and `DELETE /api/printers/overlay-tokens/{id}` require equipment administration. Creation accepts `printer_id`, the Admin view's `overlay_revision` as `revision`, `label`, `fields`, `video` and `lifetime_hours` (1, 24, 720 or 8760). The insert checks the displayed connection, camera, still and discovery revisions. Only the creation response contains the secret. Machines stores its digest, the selected fields, expiry, revocation state and binding, not the URL.

`/overlay` serves an empty app shell even in a closed workshop, never the fallback workshop HTML. The query controls presentation only; the URL fragment carries the secret. The page polls `GET /api/overlay` with a Bearer header, without cookies. A link grants only the selected fields on one printer; the server never sends a full printer, private account data, a camera address, or a control. `GET /api/overlay/stream` upgrades to a WebSocket and requires the token as its first text message within five seconds. Use `fps` for a cap, omit it for Original. The shared relay sends original H.264 as fragmented MP4 and all other pictures as individual JPEGs.

Active playback rechecks the grant and source at least every two seconds, pausing delivery during the check. A saved connection or primary camera change invalidates the corresponding grants. Discovery loss or a different discovered endpoint with the same saved selection blanks the source until the approved endpoint returns. The public page retries transient failures but stops on `401` (including expiry or revocation). Do not log fragments, Authorization headers, socket messages or creation responses.

## USB cameras

The [USB and hardware-free setup guide](../../deploy/alpha/discover.md#usb-cameras-on-the-prism3d-host) covers Compose. `PRISM3D_USB_CAMERAS` is `off` by default. `linux` lists only visible `/dev/videoN` character devices with Video4Linux major 81, USB video interface class `0e` and index zero. The service uses `/sys/dev/char` and the node's actual minor, not its container name. `test-pattern` substitutes one synthetic source. Both enabled modes use `/usr/bin/ffmpeg` from the optional `prism3d-usb` image.

`GET /api/printers/usb-cameras` requires workshop administration. It returns `devices` with opaque `id` and display `name`, without starting capture. Add/edit sends `camera_source: "usb:<id>"` only for a new selection. The existing `camera_source` column and camera revisions handle changes without a migration. The saved `camera_config.usb_id` and Moonraker choices are admin-only. The shared card shows `kind: "usb"`; neither the hardware serial nor a device path is sent to viewers.

On open the relay resolves the selected identity again and checks it before releasing the first frame. It never substitutes another camera for an absent device. One FFmpeg reader per open device produces MJPEG at 12 fps, scaled to fit 1280 × 960. The reader has a ten-second whole-frame deadline and a 4 MiB frame limit. The viewer receives one JPEG per `/camera/stream` WebSocket message so disconnects clear the last frame; `/camera/mjpeg` also accepts USB. The last viewer leaving cancels capture without a linger. The existing snapshot and finish-photo paths use the latest frame, or the configured separate JPEG endpoint. See [testing without a camera](ci.md#usb-camera-check).

## Moonraker cameras

[Add printer](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=1079-51595) ([phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=1079-51751)) defaults to **Automatic** for new Moonraker connections. To share a feed, use **Printers → … → Edit printer → Camera** ([desktop](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=1079-52097), [phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=1079-52269)). All workshop viewers of the printer can watch its selected camera, including guests in an open workshop.

- The existing HTTP session reads [Moonraker’s configured webcams](https://moonraker.readthedocs.io/en/latest/external_api/webcams/) after connecting, on reconnect and every minute. This is not USB discovery or a LAN scan. Only the list gets the printer key. The metadata request has a one-second timeout; a missing, invalid or unavailable report withdraws discovered URLs without failing printer monitoring. No automatic finish photos are taken from discovered cameras.
- `camera_source` on add/edit accepts `automatic`, `custom` (manual `camera` URL) or `disabled`. An edit may also pin `uid:<id>` from the admin-only `camera_choices`. Omit unchanged fields. Switching away from Custom removes its saved URL; forgetting a URL disables the camera. Automatic keeps its first compatible enabled UID across reordering. A pinned camera that disappears or stops being usable stays unavailable until it returns or someone changes the selection.
- Automatic playback is restricted to the printer’s own private network address. Relative paths use the printer web origin (the scheme’s default port instead of 7125; other explicit ports are retained). The relay pins the direct peer, rejects redirects and never sends printer credentials. Use **Custom URL** for a separate RTSP/MJPEG host or a stream that requires credentials. A configured numeric loopback origin is restricted to that exact peer and port for HTTP signaling.
- Cards, camera tiles and snapshot views apply reported rotation, flips and aspect ratio. [WebRTC playback](webrtc-signaling.md) uses the server’s H.264 relay for camera-streamer, go2rtc and MediaMTX. The browser never connects directly to the camera. A U1 listing the [paxx camera-streamer paths](https://github.com/paxx12-snapmaker-u1/SnapmakerU1-Extended-Firmware/blob/v2.0.0-paxx12-24/docs/camera_support.md) can fall back to that same camera’s MJPEG stream if WebRTC fails. Snapshot-only entries remain informational.

## Prusa Connect camera discovery

An authorized [Prusa MCP](https://www.prusa3d.com/p/prusa-mcp/) catalogue check for [#487](https://github.com/prism3d-app/prism3d/issues/487) on 2026-12-21 found `camera_snapshot` among 57 advertised tools. It takes a required `printer_id` and optional `organization_id`, not a camera ID. It retrieves the latest upload (typically every 10–60 seconds) and cannot trigger a new capture.

A separate, authorized call returned one MCP `image` block (inline base64 JPEG, decoded at 1920 × 1080) and one `text` block containing JSON with `printer_id`, `camera_id`, `captured_at` (RFC 3339) and `age_seconds`. The diagnostic decoded the image in memory without saving or displaying it. The tool advertised no output schema. This sample does not establish a stable camera ID, a way to select among cameras, or a supported polling interval.

The catalogue offered no camera list. Neither `printer_list` nor the matching `printer_get` response exposed a camera ID or LAN endpoint in this check. The separate [Camera Service API](https://camera-service.prusa3d.com/docs/openapi.yaml) defines optional network addresses but requires a camera token and fingerprint, not the MCP grant. Keep [manual Buddy3D setup](../../deploy/alpha/discover.md#buddy3d-camera) for live RTSP. Never infer the camera address from a printer name or IP, or publish a private binding in the workshop catalogue.

## Snapmaker U1 monitoring

The [U1 card](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=1077-51522) ([phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=1077-52037)) uses the existing Moonraker session, not a Snapmaker account. Select **Moonraker · on your network** for the [connection panel](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=1077-58886). **Cloud mode** and **LAN mode** are printer settings, not Prism3D connection states. Neither proves the cloud is reachable. No setting is changed.

On a successful U1 poll with heater readings, the session checks two optional LAN reports on first use and every five minutes. Each has a one-second deadline. A lost connection clears the cache. Missing or unsupported reports do not fail an ordinary poll.

- [Moonraker system info](https://github.com/Snapmaker/u1-moonraker/blob/5c6acec791005d9d845537ae736d7e688fb51224/moonraker/components/machine.py#L1032-L1109): read `product_info` for the U1 only. `details.firmware_version` is optional. Match nozzle diameters by T1–T4 label, preferring live extruder reports, then the product array, then Klipper configuration. These are reported sizes, not physical verification for dispatch. Migration `0053_snapmaker_hardware.sql` keeps a separate private digest of a recognized product serial. It is neither a credential nor sufficient evidence to authorize or link an account.
- [Client manager](https://github.com/Snapmaker/u1-moonraker/blob/5c6acec791005d9d845537ae736d7e688fb51224/moonraker/components/client_manager.py#L319-L324): the read-only WebSocket method `server.client_manager.info` supplies `details.configured_mode` (`cloud` or `lan`). Discard account and pairing fields. Never log raw replies or the printer API key. Use a trusted local network or HTTPS.

**Cloud access deferred under [#462](https://github.com/prism3d-app/prism3d/issues/462).** [Snapmaker’s OAuth metadata](https://api.snapmaker.com/.well-known/openid-configuration) advertises authorization code, PKCE and refresh, but no public client registration or printer scopes. The [published API description](https://api.snapmaker.com/v3/api-docs) lists only health. Before adding a personal connection, verify supported registration, delegated printer access, discovery, stable identity, renewal, revocation and polling limits. Do not reuse an official client’s session or collect Snapmaker login or pairing codes. Print preflight and confirmed local starts depend on [#31](https://github.com/prism3d-app/prism3d/issues/31), not on cloud access.

### U1 transfer preflight

For a printer saved as `snapmaker-u1`, [Moonraker staging](#direct-printing-moonraker-transfer) checks one **single-tool** desktop plate. This is a transfer check, not confirmation or permission to run G-code.

1. In Snapmaker Orca or OrcaSlicer, select the Snapmaker U1, a uniform nozzle profile and a single tool, slice the plate and export **loose G-code**, not the design project. Keep the [Orca configuration block](https://github.com/Snapmaker/OrcaSlicer/blob/4e2cec3ab81a332c18b27d05e69ddbc63438189a/src/libslic3r/GCode.cpp#L3641-L3658). A filename or generator comment is not a machine profile.
2. `production::u1::Slice::inspect` reads one explicit `T0`–`T3`, a deposition move, `printer_model = Snapmaker U1`, one or four equal nozzle diameters (0.2, 0.4, 0.6 or 0.8 mm) and the corresponding `filament_type` entry (PLA, PETG, ABS, ASA or TPU). Tool indices are zero-based: `T2` uses the third entry and appears as **T3** in the workshop. These are untrusted claims. The worker re-inspects the exact original and requires a matching reviewed nozzle in microns and one material. Re-slice ambiguous or mixed-tool exports.
3. A fresh U1 product report must identify the machine and report a firmware version. The idle probe also reads the [live extruder map and filament feeds](https://github.com/Snapmaker/u1-klipper/blob/ec74215dee209a47fcde0f5db42894fd1d4f2532/klippy/extras/print_task_config.py#L25-L41) and nozzle diameter. The logical tool must map directly to the same physical index. A missing or different nozzle, an unloaded or mismatched feed, or an unknown mapping blocks the upload. Check that head on the printer and retry; no remapping, loading or heating commands are sent.

4. Inspect the original's explicit travel, extrusion and heater commands, not slicer estimates or bounding-box comments. The worker requests fresh `toolhead.axis_minimum`, `toolhead.axis_maximum` and `configfile.settings` in the idle probe. Missing or inconsistent limits block staging. A retry repeats both inspection and the live checks.

**Surface.** Require one `curr_bed_type` in the configuration block. The supported [Snapmaker Orca U1 values](https://github.com/Snapmaker/OrcaSlicer/blob/4e2cec3ab81a332c18b27d05e69ddbc63438189a/src/libslic3r/PrintConfig.cpp#L897-L903) are `Textured PEI Plate`, `High Temp Plate` (shown as **Smooth PEI Plate**) and `Graphic Effect Plate`. Missing, duplicate, default and unsupported settings require a new export. This includes older files without that setting. The requested surface is not evidence of the installed surface; that requires [operator inspection](#u1-bed-clearance-after-transfer).

**Volume.** Keep all explicit `G0`/`G1` endpoints inside both the live travel limits and the [Orca U1 profile](https://github.com/OrcaSlicer/OrcaSlicer/blob/fdafbc2e665aa0f83d5c2bd2e895c1853c92686e/resources/profiles/Snapmaker/machine/Snapmaker%20U1%20%280.4%20nozzle%29.json) footprint (X 0.5–270.5, Y 1–271 mm), with Z 0–270 mm. The [firmware's extra travel](https://github.com/Snapmaker/u1-klipper/blob/ec74215dee209a47fcde0f5db42894fd1d4f2532/lava/printer.cfg#L151-L205) is not printable bed space. Use explicit positioning modes and space-separated millimetre moves. Relative moves require a known origin for each affected axis. Establish XYZ before extrusion. Use `M83` or `M82` with `G92 E…` to establish absolute extrusion. Disable arc fitting and custom coordinate changes; re-slice instead of editing the export.

**Heat.** Use explicit `M104`/`M109` nozzle and `M140`/`M190` bed targets. Zero turns a heater off; a deliberately unheated bed still needs an explicit zero. The worker checks positive targets, including earlier peaks and the profile's 140 °C preheats, against each heater's configured range and [U1 ratings](https://www.snapmaker.com/en/snapmaker-u1/specs) (300 °C nozzle, 100 °C bed). Every extrusion also requires a nozzle target at or above that head's `min_extrude_temp`. A target is not a measured temperature or evidence the heater has reached it.

This is a conservative transfer filter. It does not simulate firmware macros, observe the physical bed, prove material safety, or authorize a start. Unsupported commands and ambiguous inputs require a new export. `cargo test -p prism3d --lib --test production --test moonraker u1` uses synthetic exports and loopback fixtures, not a physical U1.

## Workshop screen

From the repository root, run `bun install --frozen-lockfile`, `bun run test:release` and `bun run build`. Locally, the service defaults to `host/web/dist-release/workshop` for `/`, `/login` and `/settings`; `PRISM3D_WEB_ROOT` still overrides it, and the image still uses `/app/web/dist`. `bun run dev` proxies `/api`, the login handlers and `/logout` to the service on port 8080. The dev server reads built app publications: run `bun run build:elements` first and restart Vite after rebuilding one. `just dev` runs both steps. Without a build, `/` lists printers but cannot add one, `/login` is a plain page, and `/settings` is only a placeholder. The printer API accepts JSON only, so a form on another site cannot add or change a printer.

`GET /api/printers` includes each printer's optional `location` and the catalog's `model.brand`. `GET /api/printer-models` includes the same brand; a generic model has none. Add and edit accept `location` as text of up to 80 characters after trimming. An edit that omits it keeps the saved value; blank text or `null` clears it. Changing only the location does not reconnect the printer.

For a printer saved as **Snapmaker U1**, the ordinary Moonraker status poll also reads Snapmaker's `print_stats.exception` during a paused or failed job. The four decimal fields, `level`, `id`, `index`, and `code`, make the touchscreen code. Prism3D shows its own guidance and links to the [Snapmaker U1 documentation](https://wiki.snapmaker.com/en/snapmaker_u1/troubleshooting/u1_error_codes) for the codes it knows. Unrecognized codes stay visible without a guessed diagnosis. Other Moonraker printers keep their normal Klipper error text. Changing between the U1 and generic Moonraker models replaces the session so the old decoder cannot remain active.

For Bambu, `POST /api/printers/bambu-check` (Add) and `POST /api/printers/{id}/bambu-check` (Edit) check the connection without saving or sending a control. They return `developer_mode`: `on`, `off`, or `unverified`. An absent, malformed or inconclusive mode signal is unverified; a successful status read is not evidence that commands work. The existing Add/Edit writes accept `bambu_controls` (`verified`, `monitoring_only`, or `manual`) and recheck before accepting a control choice. A connection without usable status cannot be saved for monitoring.

The fleet reports the observed `developer_mode` separately from effective `bambu_controls`. An Edit draft carries the opaque `connection_revision` it opened against; a stale revision returns 409 `printer_changed`. An Edit that enables manual controls for an unverified printer requires this revision, so a blank access-code field cannot silently reuse a changed code. Both checking and saving a different Bambu address require entering its LAN access code again; Prism3D does not send the saved code to the draft address. A probed Edit of the same connection also checks that live Developer Mode evidence has not changed while it was checking.

MQTT, the built-in cameras, and FTPS authenticate the printer before sending the LAN access code. Prism3D validates the certificate chain against the [Bambu Studio printer CA bundle](https://github.com/bambulab/BambuStudio/blob/e80c5de18619d4a242c687fe2684c53fe4501ed9/resources/cert/printer.cer) and checks that the leaf's subject Common Name exactly matches the configured serial. The printer's address is used to route the connection, not to identify it. Some cameras send only the leaf, so the process keeps a bounded cache of intermediates supplied on a connection that passed validation. Those certificates help complete later chains but never become trust anchors. A renewed leaf for the same serial is accepted if it still validates; a mismatch is not retried with verification disabled.

The session enforces access before sending printer commands. This uses the latest usable report on its live connection, not a database result from a past connection. For ordinary controls it requests fresh status if its full report is more than five minutes old. Manual confirmation belongs to the current address, serial and LAN access code. Changing the connection or accepting a reliable Off report clears it; the report reader saves that revocation before it makes the new mode available to commands, without waiting for the next telemetry poll.

Changing whether the model uses a door sensor replaces the session. If that edit does not make a fresh permission decision, it clears manual confirmation in the same save: the old reader may be waiting to record a revocation. Name, location and camera-only edits and service restarts do not clear confirmation on their own. A user can also withdraw confirmation in Edit printer even while the printer is offline. A control relying on manual confirmation must be marked `automatic: false`. Automatic commands and older requests with no marker require verification because the older caller did not identify background camera lighting. Home Assistant outlet writes are separate.

`GET /api/printers/{id}/recovery` is a private, non-cached read for an operator on an observed job. `?refresh=true` requests a full report without operating the printer. `POST` accepts only an `offer` UUID and a typed `action`; it rechecks the operator, binding and a fresh full report before enqueue. `pending` is not a printer acknowledgment. An expired or changed offer returns 409 `recovery_changed` without sending. See [ADR 0012](../adr/0012-printer-errors.md#recover-a-paused-bambu-print-110) for the recovery limits.

Separately, a fleet error can carry ordered `recovery_steps` for work a person does away from the app. These identifiers are not printer commands. The write-protected SD-card error offers `check_card_on_computer` followed by `replace_if_read_only`; the same steps produce the existing `detail` shown on the card.

`GET /api/printers/display-preference` returns `default_view` (`cards`, `compact`, or `cameras`) and `profile_scope` (the signed-in profile's UUID), and is not cacheable. `PUT` takes the same fields and returns 204, or 412 if the signed-in profile has changed since the read. The scope only guards against a stale save; the session always determines whose preference is edited. Both methods require sign-in, even in an open workshop. Settings writes the preference; opening the fleet only reads it and never waits on it to show printer cards. Interacting with a card keeps the current layout if the read is still pending, so a late default cannot dismiss the control or hide its result. The temporary layout, disclosures, and camera play choices live in the fleet visit, independently of the sidebar width and printer connections.

`GET/PUT /api/printers/camera-preferences` uses the same profile scope and write rules. Fields are `live_feeds` (`all`, `limited`, `paused`), `max_live_feeds` (1–16), `snapshot_interval_seconds` (5, 10, 15, 30, 60, or 120), and `show_without_camera`. The defaults are `all`, `2`, `10`, and `true`. Cameras view reuses `/api/printers/{id}/camera/snapshot` for bounded snapshot polling and the existing feeds for live video; collapsing a tile unmounts its reader, and a floating feed counts toward the live limit.

Camera preferences also include an optional per-profile `max_fps`. GET omits it at the original rate; PUT with `0` restores that default and omitting it preserves the saved value. The other choices are `1`, `2`, `5`, `10` and `15`. The fleet requests the chosen limit as `?fps=N` on each live `/camera/mjpeg` or `/camera/stream` request, including private Buddy3D streams. Omit the query for original playback. An invalid `fps` (including `0`) returns 400 before opening a reader.

A limited viewer samples the newest independent picture, without queuing skipped frames or repeating a stale one. WebSockets with `fps` send one binary JPEG per picture and the usual text error on failure. H.264 cameras supply only key frames in this mode. Concurrent viewers share one conversion per key frame. At most two playback conversions can occupy blocking workers across the service, even when a viewer disconnects mid-conversion. A sample older than two seconds is skipped. Snapshots and diagnostics don't queue for playback slots.

Conversion costs server CPU and does not guarantee a lower bitrate than compressed H.264. Uncapped viewers keep the original fMP4 or JPEG transport and share the same camera connection. Diagnostics, setup previews, finish photos and snapshot polling are independent of the [viewer limit](../../deploy/alpha/discover.md#limit-the-frame-rate-for-your-profile).

Machines stores fleet and camera preferences by Host profile ID in its
[own database](module-boundary-inventory.md). It applies the selected engine's
migrations at startup even if nobody changes a preference.

## Home Assistant

`crates/home-assistant` provides one connection configuration, monitor, discovery and sensor subscription per installation ([ADR 0011](../adr/0011-settings.md)). Prism3D hosts it in the bundle. Standalone Filament hosts it without a printer service. Self-hosted installs can use inventory without configuring Home Assistant. An Admin can enter the address as seen by the host and a long-lived access token in Settings → General. HTTP sends the token unencrypted; use it only on a trusted LAN. Use HTTPS with a trusted certificate across untrusted networks. Host stores the token in its own database. The browser receives the saved address and whether a token is saved, never the saved token. Protect the database and backups as you would for identity provider credentials.

In the [Home Assistant App](workshop-permissions.md#home-assistant-app), the host opens a separate authenticated WebSocket to the Supervisor Core proxy for sensors. The App database holds a stable source ID and the marker `supervisor`, not the Supervisor credential. `GET /api/settings/home-assistant/status` is read-only for verified Members and Admins. The App has no manual connection routes. Sensor failures do not change identity or block inventory. If Core cannot verify the human account itself, ingress still denies access.

`POST /api/settings/home-assistant/test` authenticates and checks the heartbeat without saving. `PUT /api/settings/home-assistant` verifies the same round trip before replacing the current connection. Both take `url` and `token`; omit `token` to reuse the saved token at the same address. A tokenless test or save changes nothing and returns 409 if another saved check supersedes it, the address no longer matches, or the saved connection changed during the check. An explicit save also returns 409 if the configuration changes during its validation. Settings reloads the saved configuration without replacing the draft. `GET /api/settings/home-assistant/devices` uses the saved connection and groups compatible, readable entities by Home Assistant device. This is a snapshot for device setup, not a feed or an automation endpoint.

The host checks the saved connection with a short-lived [WebSocket](https://developers.home-assistant.io/docs/api/websocket/) request. Each check authenticates, verifies a JSON `ping`/`pong` round trip, and closes the socket. Healthy connections are checked every 30 seconds (10 seconds for the App). A first transient failure is retried after five seconds without changing the status; two consecutive failures show Disconnected, with further retries backing off up to one minute. Explicit test failures are reported immediately; a transient error doesn't stop the scheduled checks. The browser reads the service's status. A failed draft does not replace the connection or change its saved status. To remove the connection, send `DELETE /api/settings/home-assistant?revision=...` with the revision shown when the user confirmed. A changed revision returns 409 without removing the new connection. Removal stops the checks; unlink printer power and place sensor bindings for that source first. Settings can still unlink dormant bindings from older sources even without a saved connection.

[Bambuddy](https://github.com/maziggy/bambuddy/blob/e066161fac52f23c0b218d5de8924e9af7c42fe7/backend/app/services/homeassistant.py#L263-L294) and [PrintBuddy](https://github.com/vmhomelab/printbuddy/blob/9ed31e3b82cfeae571d8b90bac04aaed5523ac36/backend/app/services/homeassistant.py#L263-L294) use an authenticated HTTP request to `/api/` to test their outbound connection and REST calls for entity operations. Prism3D checks the WebSocket path instead because discovery, readings, and controls already use it. A successful REST check would not establish that a WebSocket upgrade works. Home Assistant add-ons that connect to those applications are the opposite direction.

Only the workshop mounts printer bindings, switches and `/api/home-assistant/power/readings`. Filament owns `/api/filament/place-climate`: each device can supply one or more readings, with at most one device per role at a place. Shelves, cabinets, dryers and bundled AMS units and external holders support humidity and temperature. Only dryers accept live power and cumulative energy. Places requests up to 200 entity IDs per `POST /api/home-assistant/climate/readings`. The host checks device ownership, role, source and binding revision. A missing, invalid or reassigned measurement is unavailable, not zero. Power is normalized to W and cumulative energy to kWh; interval energy is not cumulative.

When bindings exist the host subscribes to `state_changed` without a browser. A bound event schedules a fresh registry and state snapshot, not a write of the event payload. The subscriber coalesces bursts, refreshes quiet devices every 30 seconds and retries after disconnect. It publishes only bound samples to `place_sensor_observations`. `prism3d_home_assistant::current_readings` lets a background consumer read the current place's measurements without a credential or browser session. It excludes changed bindings, superseded sources, missing values and samples older than 90 seconds. Linking a sensor alone does not start a drying session or switch a plug.

For [automatic drying](../adr/0028-drying-sessions.md), only an opted-in dryer's power updates enter `dryer_samples`. This includes explicit outages that might otherwise be overwritten by a reconnect. In all three deployments the Filament worker locks one dryer's settings, drains its samples in observation order, and commits the detector state and any resulting sessions and spool entries together. It ignores repeat or older observations. Movement triggers keep the time each spool entered and left, including during confirmation. A completed session intersects that interval with each visit; even two visits by the same spool remain separate. Closed visits are pruned once they cannot contribute.

`GET /api/filament/automatic-drying/{place}` reads the settings and sessions. Admins `PUT` or `DELETE` the settings there. Members and Admins can `PUT` a correction or `DELETE` a false detection at `/{session_id}` below that path using the observed revision. Corrections preserve the original detection boundaries and measurements. Only confirmed, assigned intervals appear in drying history. The public API labels them `source: automatic` and rejects manual patches to them. See [the operator guide](../../deploy/alpha/filament-standalone.md#automatic-drying) for recovery.

For [assisted drying](../../deploy/alpha/filament-standalone.md#assisted-drying), `POST /api/filament/assisted-drying/{place}` takes `spools`, `target_temperature_celsius`, `target_hours` and, when attaching to an active detection, its `detected_id`. The same session read above includes the plan. A manual finish at `POST /api/filament/assisted-drying/{place}/{id}/finish` takes `revision` and optionally `finished_at`; the default is the database clock. The detector drains pending readings under the same lock before completing a session. An outage leaves an assisted timer open instead of inventing a finish. Standby or manual confirmation writes the participants once; passing the planned duration never writes anything.

The draft `/drying` API uses `source: assisted`. `duration` covers the actual visit, `target_duration` and `target_temperature` are for the plan, and `session_peak_temperature` comes only from a linked sensor during the session. A target is never a reading. Missing measurements stay null. The private spool response retains `automatic_session_id` as the shared session editor's key for both sources.

Both binding APIs (`/api/settings/home-assistant/power` and `/api/filament/place-climate`) check the Home Assistant `source` from the picker. Climate setups and snapshots also carry `source_id`, an opaque ID for the current address selection. The filament service gets this address and ID, but no credential, from the `home_assistant_source` view. A stale source returns 409 with `code: home_assistant_source_changed`, and Settings refreshes the device list. Switching addresses assigns a new source ID, so old climate bindings stay unavailable even after switching back. Rotating a token at the same address preserves links; when replacing Home Assistant in place, remove and re-link its sensors rather than assuming Prism3D can detect the replacement. The power readings endpoint checks current device membership as well as entity ID and kind, and discards results when their binding revision changed while a poll was in flight.

Both binding APIs include an opaque `revision` in each listed binding and return a new one with every successful `PUT`, even for the same device and entities. Settings edits the readings on the same device and destination with `PUT …/{id}?revision=…`. This conditional update returns 409 if the saved binding no longer matches and cannot recreate a removed binding. Settings refreshes the list and requires reopening the editor. A device or source that is no longer available in discovery cannot be edited, and the saved binding is left in place. The revisionless `PUT` still supports creating a binding or updating one for the same device and source.

Remove the binding you confirmed with `DELETE …/{id}?revision=…`. The response is 204 when that revision is removed or the binding is already absent, 409 when a different revision is present, and 400 when the revision is missing or malformed. After a 409, Settings refreshes the list and requires a new confirmation.

Live wattage and the Power switch share the printer card’s control row with Light. Configured readings stay visible as unavailable during a failed poll; `0 W` is a measurement, not an outage. `POST /api/home-assistant/power/{printer_id}/switch` takes `state` (`on` or `off`) and the current binding `revision` from the readings response. A switch linked to more than one printer is read-only. The dialog confirms that turning off cuts power at the outlet, even during a print. Neither direction requires the printer to answer: Prism3D verifies the Home Assistant switch and sends the command without waiting for the printer to idle, stop moving, or cool. A 204 acknowledges the command; the card waits for a new reading before showing the new state.

Use manual power control only for a dedicated printer outlet on a trusted Home Assistant network. Prism3D cannot detect other equipment plugged into the same outlet, and Home Assistant does not make the registry check and the switch action atomic. Power-off interrupts a print and stops cooling fans; it is not a graceful or scheduled shutdown. It depends on the network, Home Assistant, and the switch, so it is not a substitute for a physical disconnect in an emergency.

Only Admins can change a manual connection, discover devices, configure bindings, request unbound climate readings or switch printer outlet power. Members and Guests can read bound telemetry without the connection address. The Settings picker supplies the device. Filament validates binding fields and source identity; the host checks registry ownership again when reading. Enable and verify Require sign-in before exposing the workshop beyond a trusted network. Use a Home Assistant account with only the permissions this integration needs. The host connects to the address an Admin supplies; use deployment egress rules if the service must be able to reach only approved destinations.

Host owns the connection, Filament owns place bindings and readings, and
Machines owns printer power bindings. Each installed owner runs its migrations
even when no connection is configured. Follow the [upgrade and restore guide](../../deploy/alpha/deployment.md#upgrade-and-restore)
for the full set of databases, keys and files. Do not restore a shared dump
into an owner database or edit SQLx history to make an older binary start.

## Filament backend mode

`FILAMENT_MODE` selects the host integration and shell, not the database
engine. The Workshop mounts Filament in `bundled` mode (the default). `standalone` uses
local sign-in and `home-assistant` requires [Supervisor ingress](workshop-permissions.md#home-assistant-app).
Each installation with Filament needs separate Host and Filament databases. Both default to
local SQLite files. To opt into PostgreSQL, set `DATABASE_URL` for Host or
`PRISM3D_FILAMENT_DATABASE_URL` for Filament, or both with distinct databases.
An empty URL is invalid. To omit inventory from the Workshop, use
`FILAMENT_PROFILE=without_filament`. Changing modes does not convert an
installation. Unknown modes and incompatible migration histories stop startup.

The same web build serves all three modes. The service sets `data-filament-host` to `standalone` or `home-assistant` on its copy of the entry document. In the App, `data-ingress-path` supplies the verified prefix for links, browser history, API requests and streams. If overriding `FILAMENT_WEB_ROOT`, keep the web build and service versions together. A missing API or failed request never selects the product. Both standalone hosts require a profile for `/settings`, even when local inventory is open. In the bundle Prism3D serves the integrated `/settings` page.

Standalone hosts [local sign-in](../../deploy/alpha/filament-standalone.md) with its own `PRISM3D_SESSION_KEY`, `PRISM3D_PUBLIC_URL` and optional `PRISM3D_PROVIDERS_FILE`. The public origin is used for login, passkeys and label links. Use the same catalog and web-root configuration as the bundle. `FILAMENT_BIND` defaults to `127.0.0.1:8080` in standalone mode. Keep the listener private behind Caddy, which supplies the verified client address for Spoolman. Only the bundle accepts a proxy's identity decision. See [workshop permissions](workshop-permissions.md).

The service runs inventory, change streams, scoped client operations, Spoolman and optional [Home Assistant sensors](#home-assistant) without a printer worker. Printer slots, live RFID discovery and printer controls are not mounted. Run `cargo test -p filament-service standalone` to exercise these paths with disposable Postgres and fixtures.

## Filament catalog and library

Filament details come from the [Open Filament Database](https://openfilamentdatabase.org) (MIT). The image build downloads it and runs `scripts/filaments.ts`, which keeps only what the details show and writes `filaments.json` with the dataset's license to `/usr/share/prism3d/`. `PRISM3D_FILAMENTS` points the service at another copy. Without one, which is usual in development, the details show only what the printer reports. To try it locally, run `bun scripts/filaments.ts /tmp/filaments`, then `export PRISM3D_FILAMENTS=/tmp/filaments/filaments.json` before starting the service.

The filament catalog is built apart from Prism3D, in [prism3d-app/prism3d-filament-catalog](https://github.com/prism3d-app/prism3d-filament-catalog), which merges the Open Filament Database, OpenPrintTag and makers' own data by the rules documented there ([ADR 0016](../adr/0016-merged-filament-catalog.md)), and publishes the result to `ghcr.io/prism3d-app/filament-catalog` ([ADR 0018](../adr/0018-published-filament-catalog.md)). The image build's `catalog` stage pulls that OCI artifact with [oras](https://oras.land), at the tag and digest pinned on the `FROM` line of `docker/filament-catalog.Dockerfile`, a file that is never built. Catalogs are numbered 1, 2, 3…; the ones named for their date, such as `2026.12.12.4`, came before them, and Dependabot ignores those. The `catalog` stage reads its reference from there, and Dependabot proposes a newer catalog by moving it, so a new catalog reaches Prism3D only through a pull request, and one whose schema Prism3D does not read fails that pull request's `check-catalog` instead of every build. The build argument `FILAMENT_CATALOG_REFERENCE` names another reference for one build, such as `ghcr.io/prism3d-app/filament-catalog:21` (`docker compose build filament` passes the variable of the same name through). `docker/fetch-catalog.sh` fetches the manifest by its digest when the reference has one, refuses a tag that is not the version the catalog's manifest names, and refuses any artifact type but `application/vnd.burdick-dev.filament-catalog.v10`, checks `catalog.sqlite.gz` and `manifest.json` against the registry's digests and `catalog.sqlite.gz` against the sha256 in `manifest.json`, and writes `catalog.sqlite.gz` and `manifest.json` to `/usr/share/filament/catalog/` together (into a new folder that then takes the old one's place, so the two never come from different versions), with the catalog's license and every source's credit in `/usr/share/filament/licenses/filament-catalog.txt`. The version the image carries is in `manifest.json`, and the catalog page shows it. The build then runs `filament-service check-catalog` on what it bundled, so an image never carries a catalog the service would refuse. At startup, and in `check-catalog`, the filament service refuses `catalog.sqlite.gz` unless its sha256 is the one `manifest.json` lists, unpacks it into an in-memory SQLite database, and checks it: the schema (below); that every source a row names, as an origin, a result's, an erratum's, a link's or an alias's source or in a `sources` map, is in the `sources` table and known to Prism3D; that every JSON column parses as its readers expect (`diameters` numbers, `hexes`, `families` and `traits` text, `families` only the filter's nine, `sources` objects of ids); that no alias is another color's own id or names a color the catalog lacks; and that every erratum, a value the catalog holds back from a maker's sheet, is of a kind Prism3D knows (`failed_check`, `doubted` or `excluded_by_rule` for a value, `sheet_held_back`, `not_fetched` or `not_read` for a whole sheet); that every data sheet result has a value, a range or a bound, and says its test pieces were `printed`, `moulded` or `annealed` or says nothing; and that every filament type a filament, a type's value or the type a value was taken for names is in `types`, every type value is for a setting or property Prism3D knows (`nozzle`, `bed`, `chamber`, `print_speed`, `drying_temp`, `drying_hours`, `density`, `glass_transition`, `melting_temperature` or `enclosure`), its source is the catalog's hand-written `table` or the `catalog`'s own filaments, and an enclosure's `level` is `required`, `recommended` or `not_needed`. It then closes the database to writes and answers every catalog question from it with SQL; it fetches nothing while it runs. A question it cannot answer is a 500 through `Failure`, logged; a search of more than 12 words or 200 characters is refused with 422, never cut short. A color id is looked up in `color_aliases` first, then in `colors`. Every value carries the source it came from, in a `sources` map beside it, and every answer carries the credit built from the catalog's `sources` table. The service reads exactly the schema in `crates/filament/src/catalog/schema.sql`, a copy of the published one, and refuses any other: to take a new catalog schema, replace that file with `sqlite3 catalog.sqlite .schema` and update the test catalog's rows in `crates/test-support/catalog.sql`, which the tests load into that schema.

The API answers four calls:
- `GET /api/filament/catalog` gives the counts, the material and brand filters, and the credit.
- `GET /api/filament/catalog/filaments` takes `q`, `material`, `brand`, `color`, `trait`, `offset` and `limit`, and returns a page of cards.
- `GET /api/filament/catalog/filaments/{id}` returns one filament with its colors, print settings, material, data sheet, sizes and store links, and its `type` (or `null`): the filament type the catalog places it in, such as PLA-CF, with `id`, `name`, `base`, `trait` and `values`, by property, each with its `default` and `usual` range (`null` when the catalog's table says the setting is not needed or the plastic has none), `from_type`, the type it was taken for (`{id, name}`, the type itself or its base, as in "default for PLA"), and its `source`: `table` with the `url` of the page that states it, or `catalog` with the `count` of the type's filaments it was worked out from.
- `GET /api/filament/catalog/colors/{id}` returns one color with its filament, and how many spools you own of it.

Every answer carries the credit, which the app shows wherever it shows catalog data.

For [localized color names (#740)](https://github.com/prism3d-app/prism3d/issues/740), the catalog browser sends
an optional `locale` query parameter on those search and detail routes. It uses the browser's preferred language
until [#109](https://github.com/prism3d-app/prism3d/issues/109) defines an app locale. Locale is part of the
read's cache key, not part of the page address. The filament detail adds `localized_names`, a sparse map
from canonical color ID to localized name, when it has any names; the color detail adds `localized_name`
when it has one. Neither replaces `name`. The Colors grid and color heading use the localized name when
available. Only the color detail shows the original below the heading, and only when the names differ.

The reader checks the exact language tag first, then less specific tags of the same language (e.g. `en-GB`
then `en`). An omitted, invalid or unsupported locale, or a color with no name for that locale, uses the
original. Each search word can match the canonical name or the same resolved name that the grid shows,
in addition to the existing filament search fields. Unlocalized reads, the public API, labels and
previews, spool records, matching and imports use canonical data. The producer
([catalog #231](https://github.com/prism3d-app/prism3d-filament-catalog/issues/231)) owns the reviewed rows, keyed
by canonical color ID and locale in `color_names`, and their provenance. The first artifact with this
table is catalog 21.

For [approximate swatches (#742)](https://github.com/prism3d-app/prism3d/issues/742), the browser routes
read the catalog's `color_swatches` table. A sourced HEX takes precedence, including a multi-color
list, then a reviewed display-only approximation, then a neutral placeholder. Card `swatches`
contain display HEX values or `null` for a placeholder. Filament detail adds a sparse `approximate_swatches`
map keyed by canonical color ID, and color detail adds `approximate_swatch`, only when used. These
fields do not replace `hex` or `hexes`, and are not part of filtering, matching, labels or the public API.

The filament service draws labels, Classic 40 × 30 mm ([ADR 0017](../adr/0017-filament-labels.md)). `GET /api/filament/labels/colors/{id}.{png|svg|pdf}` draws a color's catalog label, whose QR code opens its page. `GET /api/filament/labels/spools/{code}.{png|svg|pdf}` draws a spool's library label, with its code, whose QR code opens `/filament/s/{code}`. The query takes:
- `rgb`: `hex`, `rgb` or `none`.
- `slot1` to `slot4`: `nozzle`, `bed`, `dry`, `td`, `fan`, `chamber`, `max_flow`, `density` or `empty`. A library label can also show `home`, the name of the spool's home (`home_place_id`), or a dash without one. Labels print only values that don't change as the spool is used or moved. A library label defaults to Nozzle, Bed, Dry and Chamber; a catalog label to Nozzle, Bed, Dry and TD.
- `download`: saves the file instead of showing it.

`GET /api/filament/labels/new/spool.{png|svg|pdf}` previews the library label a spool will get before it is added, without the code it gets then and with a QR code as big as a spool's that opens none, for Add a spool and Add a custom spool: the query names a catalog `color` (with `like`, a spool whose edited values it keeps) or a `custom` spool as JSON (`from` and `values`, as the custom create takes them), the `grams` it starts with, and the `place` it goes in, whose name the Home slot prints when that place becomes its home (a shelf or cabinet, as adding a spool decides), besides the choices above. Values the form cannot save yet are drawn as they are; it answers 422 for a `custom` it cannot read or a `like` no spool has. Save and print label saves, then opens the new spool's label in a tab, as the spool page's View does. A choice the label cannot print answers 400. The PNG is 320 × 240, one pixel per 203 dpi printer dot, and the QR code's squares sit on whole dots. The SVG carries its text as outlines, and the PDF is one 40 × 30 mm page. The QR codes start from `PRISM3D_PUBLIC_URL`, which the filament service requires, as prism3d does. The label code is in `crates/filament/src/label/`, with Figtree in `crates/filament/fonts/` under the SIL Open Font License.

The Filament app is its own build, at `/filament` on a phone and at a desk ([ADR 0008](../adr/0008-frontend-composition.md)). From the repository root, `bun run --cwd apps/filament/web build` builds its Lit elements and manifest. `bun run build` assembles the release documents and assets in `host/web/dist-release/filament`. After building the app publications, `bun run dev:filament` serves the development document at <http://127.0.0.1:5174/filament/> with `/api` sent to port 8080. `just dev filament` builds the publications and then starts that server. The Filament service serves the documents at `/filament` and every page under it, and the same app assets at `/filament/assets/`. `FILAMENT_WEB_ROOT` selects the release build; the image puts it in `/usr/share/filament/web`. Without a build those addresses answer 404 and the API still works. `FILAMENT_CATALOG` points the service at another folder.
- Without `catalog.sqlite.gz` there, the catalog is empty and the service still starts.
- Without `manifest.json` beside it, or with one that lists another sha256, startup stops.
- A catalog it cannot read, or that fails a check above, stops startup.

To try it locally, pull a catalog into a folder and set `FILAMENT_CATALOG` to it: `sh docker/fetch-catalog.sh docker/filament-catalog.Dockerfile /tmp/catalog` with `oras` and `jq` installed, or run `uv run catalog-publish <dir> <version>` in the catalog repository and point `FILAMENT_CATALOG` at that folder.

Spools are added from a catalog color, as custom spools, or with their filament to be chosen. `POST /api/filament/spools` takes one of `color_id`, `custom` or `to_choose`, `count` (1 to 50, default 1), `starting_weight_grams`, `bought_as` (`spool`, `cardboard` or `refill`), and optionally `empty_spool_weight_grams`, `place_id` (with a `position` when it is an AMS), `price` with `currency`, `seller`, `bought_on`, `lot`, `nfc_tag`, `rfid_tag` (`kind`, only `bambu_rfid` so far, `value`, and the slot the printer reads it in: `printer` with the AMS `unit_id` and `slot`, or the external `holder`) `remaining_weight_grams` (more than 0 g and no more than the starting weight; a new spool has its starting weight left), `size` (`weight`, `diameter` and `refill`), the color's size it was bought in, and `like`, the code of a spool whose edited values new spools of a catalog color keep (Add another like this; refused with `custom`, and 422 for a code no spool has). A custom spool sends `custom` with `from` (`{"filament": id}` to copy everything a catalog filament has but a color, `{"spool": code}` to copy one of your spools' values with their edits, or null to start blank) and `values`, the values typed over them by the keys edits use (such as `brand` or `color.hex`), and must send `size`. Its copy is stored with no link and no catalog ids, and it needs a brand, product name, material and colour name and a six-digit hex, or is refused with 422; a spool with no `catalog_id` is never stored without its copy, except one whose filament is to be chosen, which has neither. A tag is for one spool only. It answers 201 with each new spool's id and code, 422 with an `error` the app can show when the form breaks a rule, and 409 when the NFC or RFID tag is already on another spool. Each spool gets its own code when it is added: five characters drawn at random from capital letters and digits without 0, O, 1, I and L, such as `K7Q2M`. Codes are found in capitals or lower case. The number a spool is stored under is never shown; it is kept for the Spoolman-compatible API (ADR 0014). A refill has no spool of its own, so it takes no empty-spool weight. `GET /api/filament/spools` lists the spools you have, archived ones left out, grouped by filament (brand, then name) with each group's spools in the order they were added, and counts them: all, in a printer (an AMS or external holder), in a dryer, and running low, which is below a quarter of the starting weight. A spool without a copy of a catalog color is still listed, in a last group with no filament. `GET /api/filament/spools/{code}` opens one spool by the code on its label, archived or not, with what it was bought as, its purchase, its place and its filament's data sheet results (`datasheet`), and answers 404 for a code no spool has. The app's My spools page is at `/filament/spools`, where `/filament` opens; a spool's page is `/filament/spools/{code}`, and an address with a spool's number from before codes, `/filament/spools/{number}` or a label's `/filament/s/{number}`, redirects there with its query; and Add a spool is `/filament/spools/new?filament={id}&color={id}`, opened from a color on a filament's page. Add a custom spool is `/filament/spools/new?custom`, linked wherever a catalog search finds nothing, and `/filament/spools/new?like={code}` (a spool page's More, Add another like this) opens Add a spool of the spool's color, keeping its edited values, or Add a custom spool for a custom spool, filled with its values, size, how it was bought, seller and price. Catalog cards and the filament page count the spools you own, and `owned=true` keeps only filaments you own.

Each spool keeps its own copy of what the catalog has for its color, filament, brand and size, without store links, sheet links or photos (`spools.details`, JSON with a `schema` number), and the values edited on it (`details_edited`, by field, such as `color.hex`), which win over the copy. `GET /api/filament/spools/{code}/details` answers a spool's `values` (the copy with its edits), the `copy`, the keys that are `yours`, and whether it is `custom`; 409 while it has no copy. `PATCH` on it takes a map of keys to values, or to null to go back to the copied value, checks the result as a custom spool is checked, and records `edited` with `details`, each key's edit `from` and `to`; it answers the spool, which carries `custom`. `catalog_id` is the spool's link to its catalog color; a custom spool, which the catalog lacks, has a copy and no link. An edited `size.diameter` is also the spool's filament `diameters`, so every list shows it, and a custom spool's diameters are its size's. Every list and page reads a spool's values from its copy, never from the catalog: My spools, one spool, Places and one place, Used up, drying runs, the untagged spools, a printer slot's spool, the mismatch a place reports, and the library label. The copy and its rules are in `crates/filament/src/details/`. When the filament service starts, after its migrations and before it listens, it fills the copy of every linked spool that has none and updates every copy taken from another catalog version. It keeps the size a copy names; a spool without one gets the color's size of its starting weight that is a refill when the spool is, else the color's only size, else only the diameter when the filament has one. A copy that changed records `details_updated` in the spool's history with the fields that changed; edited values are never touched. A spool whose color the loaded catalog lacks, as an older or empty catalog may, keeps its link and its copy, and a spool with no copy yet gets one from the first catalog that has its color (ADR 0018).

A custom spool can be linked to the catalog later; Prism3D suggests the link and the person confirms it, never linking on its own. A custom spool matches a catalog color by the catalog build's rules (ADR 0016): its brand by name with case and punctuation ignored, then the words of its material, product and colour name, which must be the same as the color's, or hold or be held by them with hexes close. With hexes close, a near miss also counts as the same word: two words of at least 4 letters one edit apart, a letter added, left out or changed, or two letters next to each other swapped ("Gary" for "Gray", "Sparkel" for "Sparkle"). The same words beat near misses, which beat words held; then the nearest hex wins, then the lowest id. Only these suggestions allow near misses; the catalog build and a printer slot's color match as before. `GET /api/filament/spools/links` lists the custom spools you have, used up ones left out, that match, one suggestion per catalog `color` with its `filament`, the `spools` by code, and `rows`: each value the spools and the catalog both have and that differ, by the key edits use (`key`, the spools' value `spool`, the catalog's `catalog`, and the `spools` that have it), one row for each distinct value among the spools. A value only a spool has is not listed. `GET /api/filament/spools/{code}/link` answers the same for one custom spool, used up or not, or null when it is linked or matches nothing; 404 for a code no spool has. With `color`, a catalog color the person found, it answers that color's rows for the spool instead, whether or not it matches: 409 for a linked spool and 422 for a color the catalog lacks. `POST /api/filament/spools/link` takes `color_id`, `spools` (1 to 50 codes) and `choices`, one for each row, with its `key`, `spool` and `catalog` values and `keep` (`spool` or `catalog`). Each spool's copy becomes the catalog's in its size, `catalog_id` is set, and its edits become the values it keeps and the values only it has, so they stay when the catalog changes; it records `linked` with the `catalog_id`, `catalog_version` and the keys `kept`. It answers the linked `spools`, 404 for a code no spool has, 409 for a spool already linked or a row with no choice (the spools changed since they were read), and 422 for a color the catalog lacks. My spools shows a strip for each suggestion and the page of a custom spool it names shows one. A custom spool's page always has Link to the catalog in its header and More menu: with a suggestion it opens the dialog for it, and without one a search where the person finds the catalog filament, picks one of its colours, and Next opens the dialog for that colour; Review and link opens the dialog, where the catalog's value is chosen for each row until the person picks the spool's.

A spool's filament can be left to be chosen (ADR 0026), as an invoice line no catalog color matched is. `POST /api/filament/spools` takes `to_choose` in place of `color_id` or `custom`: the `name` the seller gave it, such as `Ocean Blue`, and up to 20 `candidates`, the ids of the catalog colors it likely is; 422 for a blank name, more candidates, or `like`. It is stored in `spools.to_choose` with no link and no copy, and the database keeps it from having either. It is not a custom spool: it has no values to edit (`GET …/details` answers 409), and no link is ever suggested for it. My spools lists it in its own group, `to_choose` true and `filament` null, after the filaments and before spools whose color left the catalog; each spool, there and on its page, carries `to_choose`, the name. The mismatch a place reports leaves it out, as it has no values to compare, until its filament is chosen. `GET /api/filament/spools/{code}/choices` answers its `name`, the `candidates` the catalog still has, each with its `id`, `filament_id`, `brand`, `filament`, `material`, `color` and `hex`, and the catalog's credit, `attribution`, which Choose filament shows; 404 for a code no spool has and 409 once its filament is chosen. Choosing it is a link: `POST /api/filament/spools/link` with the color and the spool, and no `choices`. The spool gets the catalog's copy in the size its weight and how it was bought suggest, and loses `to_choose`. It records `linked` with `chosen` true; its code, place, purchase and tags stay. Its page names it by the name, says the filament is to be chosen, and has Choose filament: the candidates, each chosen at once, and a search of the catalog, open at once when there are none. My spools' Choose a match opens the page with Choose filament open (`?choose`).

A spool can be added on order (ADR 0026): bought but not yet arrived. `POST /api/filament/spools` takes `on_order` true, and refuses it with a place, a position, a tag or `remaining_weight_grams` (422); the database keeps a spool on order without a place, home, spot or position, and never archived. It counts in no stock: My spools, Places, the catalog's owned counts and the import's spools in stock leave it out, and `GET /api/filament/spools` counts it as `on_order`. `GET /api/filament/spools/on-order` lists the spools on order, the oldest order first, each with its `code`, `color`, `filament`, `to_choose`, `starting_grams`, `price`, `currency`, `bought_on`, `seller` and `order_number`. Everything that needs the spool in hand refuses it with 409, "This spool is on order. Receive it first.": a move, Return, a weighing, used up and archive, a tag, an RFID link, a holder and reported usage; a drying run does too, naming the spool; a delete that names it as the replacement is refused with 422. Its details and purchase can still be edited, and it can be deleted. `POST /api/filament/spools/receive` takes `spools`, up to 100 codes, and `to`, a place with its spot or, for one spool, an AMS position, as a move takes them. It takes each spool off order and moves it there in one change, recording `received` then `moved`, so a shelf or cabinet becomes its home; 422 with no spools, no place, a position for several, or an external holder for several, as it holds one, 404 for a code no spool has, and 409 for a spool not on order. Its page carries `on_order`. The Spoolman-compatible API never shows a spool on order: lists, filaments, its own id (404) and the websocket leave it out until it is received, when the websocket sends it as `added`. The public API shows it with the state `on_order`, which `?state=on_order` lists, and refuses the same changes with a conflict. My spools' Show has On order (`?ordered=true`), which lists the spools on order to open or receive, one at a time or several selected together. Receive is `/filament/receive?spools={code},{code}`: choose a place, confirm without labels or with them, and the received page says where they went, which of the order are still on order, and links each label.

Importing spools from a Spoolman or 3D Filament Profiles file starts with a preview that stores nothing. `POST /api/filament/import/preview` takes `source` (`spoolman` or `filament_profiles`) and `file`, the file's text, and answers what the import's four steps show; 422 with the reader's `error` for a file it cannot read. The web app keeps the file and the person's choices between steps, and the import works the same preview out again from the same file. `file` counts spools, filaments and used-up spools, and the prices with and without a currency, with the currency the file gives most. `filaments` groups spools by the file's filament id, else by brand, product, color name and maker's code with case and spaces ignored; each has a `key` and a `match`: `matched` (one catalog color, by the maker's code where the catalog keeps it as a size's SKU, or by the custom spool matcher's same words), `choose` (that matcher's other colors, best first), `filament_only` (the catalog has the filament but not the color) or `not_in_catalog`. `differences` lists, per filament, each copied value its spools disagree on, one choice per distinct value with its spools, the most common `preselected`. `refills` groups refills by empty-spool weight with your reusable spool types of that weight.

`places` sorts each location into `yours` (a shelf, cabinet or dryer of that name, case and spaces ignored), `on_printer` (an AMS or holder name, a printer's name, or the word AMS), `close` (the same words in another order, one holding the other, or near misses) or `new`, and counts `not_placed`. Exact matches keep their place. All other locations default to **Holding**, including `on_printer` (`printer_destination` is now null). `already_here` lists spools an earlier import recorded in `spool_imports` (by `source` and `source_id`), or whose tag is linked to a spool, and leaves them out of the rest; `likely_duplicates` names hand-added spools of the same matched color with the same starting or remaining weight. `summary` has step 4's counts. The rules are in `crates/filament/src/import/plan/`.

Adding spools from an invoice ([ADR 0026](../adr/0026-spools-from-invoices.md)) starts with a review that stores nothing. `POST /api/filament/invoices/review` takes the file itself as `application/octet-stream`, at most 16 MiB; any other content type is 415, so a page on another site cannot send one without a preflight. The file is a PDF, an image or an email saved as `.eml`, and the service reads it on a blocking thread and never stores or logs it. A vendor's parser reads it: Bambu Lab's invoice PDF and its order emails, Prusa's receipt PDF from Global-e, or either PDF attached to an email. The answer has `vendor`, `order` (`seller`, `order_number`, `bought_on` from the order date, else the invoice date, and `currency`), `lines`, `spools`, `total` and `repeat`. Each line has its `quantity`, `pack` and `spools`, its `total` after promotions and before tax and shipping, `price_each` (the total shared evenly among its spools, half a cent rounding up; 0 for a `gift`), the file's `color`, `code`, `bought_as` and `net_grams`, and a `match`: `matched` with the catalog `color` that has the maker's code, or the line's name when it has no code; `unmatched` with any `candidates`; `bundle` with the `candidates` each of its spools' colors is chosen from; or `not_filament`. A bundle's `pack` is the count its name gives, such as 6 for `5+1 FREE`; when the name gives none, `pack`, `spools` and `price_each` are null and the page asks for the count, and the answer's `spools` leaves that line out. `repeat` gives `added_on` and `spools` when spools from the same seller and order number are already in the library. A file no parser reads is 422 with `code` `no_parser` and its `kind` (`pdf`, `email` or `image`), for the AI reader; a file that is not one of those is `not_supported`, a PDF that does not open is `unreadable`, and a larger file is `too_large`. The parsers are in `crates/filament/src/invoice/`.

`POST /api/filament/invoices/import` stores the reviewed purchase. The file is not sent again: the page sends `order` as the review gave it, and `lines`, each filament line it keeps with its `name`, `total`, `gift`, `bought_as` and `net_grams` and its `spools`, one entry each: a catalog `color_id`, or the `candidates` of a spool whose filament is to be chosen, which keeps the line's name. Then either `on_order` true, or `to`, a place with its spot or, for one spool, an AMS position, as Receive takes them. Each spool gets the order's seller, order number and bought-on date, and its line's total shared evenly among the line's spools to the cent, half a cent rounding up, in the order's currency; a gift is 0.00 with the note `Gift`, and an order without a currency adds no prices. A line that does not give the grams is 1000 g, and one that does not say how it was bought is a spool. Every spool is added, and those that arrived moved to the place, in one change: it answers 201 with each spool's `id` and `code` in line order, and 422 with an `error` when a spool breaks a rule of Add a spool, the place refuses them, several are sent to an external holder, a line's total is below 0, there are no spools or more than 200, or a place is sent with `on_order` or none without it; then nothing is added. My spools' Add a spool opens `/filament/spools/new`, which with nothing in its query asks how to start: Add from invoice (`/filament/invoice`) or Choose from catalog. The review's Choose arrival asks whether the spools arrived; Arrived chooses a place and whether to open the labels, On order goes straight on, and Check and import shows what will be added before it is. When the service refuses the import, the page says nothing was added and offers the review again; when no answer comes, it says the spools may have been added and offers My spools and On order to check, not another import.

`POST /api/filament/import` imports the file: it takes the preview's `source` and `file` with the person's choices, works the preview out again from the same file and what you have, read in the transaction it then stores everything in, all of it or nothing, and answers 201 with `spools` (how many were added), their `codes` in file order, `places_created`, `reusable_spools_created` and `skipped`. Each choice is keyed by the preview's own keys, and one left out takes the preview's default: `currency` for prices with none (needed when any spool added has one, three letters); `used_up` (default true: used-up spools come in used up, keeping their price and dates); `filaments` by `key`, `{"color_id"}` for any catalog color or `{"custom": true}` (from the catalog filament when the match is `filament_only`), else a `matched` filament takes its color and any other is a custom spool; `differences` by `key` and `field`, one of its choices' values, else the preselected one, set on every spool of that filament; `refills`, a list of `empty_grams` with `reusable_spool_id` (one of yours of that weight) or `name` (a new type), else your first type of that weight, else a new one named for the weight, and none for refills without a weight; `places` by location `text`, `{"place_id"}` (one of your shelves, cabinets or dryers), `{"create": true, "name"}` (a shelf of one column and one row, named as the file names it without a `name`) or `{"not_placed": true}`, else a location that is yours goes there and any other comes in not placed; `on_printer`, `{"place_id"}` or `{"not_placed": true}` for spools the file puts on a printer, else the preview's `printer_destination`; and `skip`, the likely duplicates unticked. It answers 422 with an `error` for a file it cannot read or a choice that does not fit the preview, such as a key, location or weight the preview lacks, a color the catalog lacks, or a place that is not one of your storage places: the import never puts a spool into a printer, an AMS or onto an external holder, and never adds one. Each spool gets its own code, as one added by hand does, linked to its color with the file's values that differ from the catalog's as its own edits (a temperature is one value, the same as the catalog's when the catalog's range holds it), or a custom spool of the file's values (a brand, product, material or color name the file lacks reads "Unknown brand", and so on). Its starting weight is the file's, else the smallest size its color (or a custom spool's catalog filament) is sold in that holds what is left, else 1 kg, never less than what is left; a spool the file marks used up, or with 0 g left, comes in used up and not placed, with no tags. Its seller is the purchase link's site; its notes are the file's notes, its purchase notes, then the purchase link, last dried date, flow ratio, pressure advance, Bambu Lab filament ID and every other value Prism3D has no field for, each a "Label: value" line. Its NFC tags are linked unless a spool has them, and `spool_imports` records it. Its history records `added`, with `imported_from`, and `used_up` with `cause` `imported` for a used-up one. A 3D Filament Profiles file's `material` is the plastic and `material_type` the maker's line, so `PLA` and `Basic` read as PLA Basic in PLA.

Each change to a spool goes into its history, `spool_events`, which `GET /api/filament/spools/{code}` answers
oldest first with the spool's holder: its own spool with its empty weight, a reusable spool type, or none for a
refill not yet on one. `PATCH /api/filament/spools/{code}` edits the starting weight, its own spool's empty
weight, and the purchase, lot and notes; every field is sent, so a blank one clears it, and how it was bought
never changes. `POST …/{code}/weight` takes `scale_grams` (the holder's empty weight is taken off) or
`remaining_grams`, not both; reaching 0 g uses the spool up. `POST …/used-up` sets it to 0 g and archives it;
`POST …/archive` takes a `reason` (`given_away`, `damaged` or `other`) for a spool that leaves with filament
left. Both release its NFC and RFID tags. `POST …/restore` takes a weighing like `…/weight` and puts an
archived spool back; its tags stay released.

`DELETE /api/filament/spools/{code}` removes a spool added by mistake
with its history, and answers 409 once prints, drying or job records name it, unless it names a `replacement`
spool's code: then its prints, drying runs, local job records, tags and the prints and usage reports API clients sent
for it move there, a client's print joining the same print on the replacement, each print keeping the starting
weight it was charged from (`spool_prints.charged_net_grams`), and the grams its prints took off come off the
replacement too, down to 0 g, unless `take_usage=false`; the replacement's history records `took_over`. It takes
the print usage lock, after applying what printers reported. `GET …/{code}/deleting` answers what would move
(`prints`, `grams`, `drying_runs`, `tags`) for the delete dialog. `POST …/{code}/removed` removes a used-up
spool (`removed_at`), which leaves My spools, Used up and their count, and `DELETE …/{code}/removed` restores
it, still used up; its page still opens, and a removed spool is restored before it is put back.

`GET /api/filament/reusable-spools` and `POST` (a `name` and `empty_weight_grams`) keep the reusable spool types, and
`PUT …/{code}/holder` with `reusable_spool_id` puts a spool on one, changing only its empty weight.
`GET /api/filament/spools/used-up` lists archived spools, newest first, and My spools counts them as `used_up`.
A change to a used up spool other than an edit or putting it back answers 409.

`GET /api/filament/places` lists places in your order with the spools in each, and `not_placed`.
AMS units and external holders come from printer reports ([ADR 0019](../adr/0019-physical-places.md)).
Machines records each changed position, empty or not. A unit that disappears from a responding printer's
report becomes detached; an unreachable printer does not change the positions. Filament reads the Machines
materials contract, never the printer tables. An in-process wake prompts catch-up after commit. Startup
and periodic reads cover missed wakes.

When a printer reads an active RFID tag in an AMS position or on an external holder, Filament moves the
spool there and unplaces any other occupant. An empty spot leaves its spools unplaced, tagged or not.
Each move records `moved` with `from`, `to` and the `printer`'s name and keeps the spool's home.
Filament announces committed changes through its own stream.

Only reports for an `attached` AMS or holder count. A later manual move wins: every affected spool's
`spools.placed_at` must be no later than the printer's `seen_at`. Filament records the last report for
each position or holder in `printer_reports_applied` to reject duplicate and older reports.
A spot that reports a loaded spool without a tag the workshop
knows moves nothing; when it differs in material or color from every spool without a printer's tag placed there,
its place card's `reported` lists it (`position`, null on a holder, and `filament`, such as "Orange PETG": the
catalog's name for the color when the brand's product matches, else the color's family, then the material).

A Places chip in no place has `taken_out` (`from`, `at`) when its last move took it out of a place, and a place's
`printer` has `offline`. An AMS (`kind` `ams`) is added the first time a printer reports it, named after the
printer and its unit letter ("H2D A", with a number added when the name is taken), recognized by its serial number
when the printer reports one and otherwise by its printer and unit id, and follows the printer now reporting it
with its spools and its name. Its card has `unit_model`, `positions`, `attached` and `printer` (`id`, `name`,
`model`: the printer it is on, or was last on). An external holder (`kind` `external`, its `label` such as
"External left") is named after its printer as the printer is named now, as in "H2D External left"; a printer that
reports none has one "External" holder.

`POST /api/filament/places` and `PATCH …/places/{id}` take a `name`, a `kind` when adding (`shelf`,
`cabinet` or `dryer`), and for a shelf or cabinet its `columns` and `rows` (1 to 99 each, default 1) and, for a
cabinet, `dehumidifier`; places do not nest ([ADR 0019](../adr/0019-physical-places.md)). An edit that would
remove a column or row where a spool sits, or has its home, answers 409 naming those spools. `PATCH` renames an
AMS (only `name`; 422 for anything else) and answers 409 for an external holder. `DELETE …/places/{id}` answers
409 while spools are in it, and for an AMS or external holder a printer still reports. `PUT …/places/order`
takes `ids`. `GET …/places/{id}` answers the place, with its `columns`, `rows` and `dehumidifier`, and My
spools for the spools in it.

`PUT /api/filament/spools/{code}/place` with `place_id` (or null) and, on a shelf or
cabinet, an optional `column` and `row` (only `row` when it has one column), or in an AMS an optional `position`,
moves a spool and records `moved` in its history; a spool can sit on a shelf with no spot. A spool's place carries
its `column` and `row` or `position`, and its `path` reads them, as in "Cube shelf, column 3, row 1" or "H2D A,
position 3"; moving it into an AMS or onto an external holder keeps its home. Moving it onto a shelf or cabinet
makes that place and spot its home (a spool's `home` has `path`, `column` and `row`, and a Places chip has its
home's `path` as `home`), and `POST …/{code}/return` moves it back to that spot, or answers 409 when it has
none.

`POST /api/filament/drying` records one drying run for `spools` (by code) with `temperature_celsius`,
`hours` and `started_at`, in a dryer's `place_id` or in none (somewhere else, which `notes` can name); it moves no
spool, and answers 422 for a used-up spool, a place that is not a dryer, or a start in the future.
`PATCH /api/filament/drying/{id}` corrects a run's temperature, hours and start, and answers 409 for a run an AMS
recorded. A public API client's usage report (`POST /api/filament/v1/spools/{code}/usage`) takes its grams off the
spool, never below 0 g, and records `usage_reported`; reports with one print id from one client add up to one row
of `client_prints`, which a spool's Recent prints lists with the jobs it fed, and a report sent with a `report_id`
is kept in `client_usage_reports`, so a retry is counted once. A spool answers its runs newest first as `drying`,
each with `updated_at` (when it was recorded or last corrected), and a place answers `last_dried`.

A printer reports each slot's RFID tag as `tag` (`kind` and `value`; for Bambu Lab the tray UUID both of a spool's chips
carry). `GET /api/filament/printer-slot` takes a slot's `tag_kind` and `tag`, `brand`, `product` and `color` as
the printer describes it, and the workshop's `printer` id with the slot's AMS `unit_id` and `slot` number or its
external `holder`, and answers the spool with that tag (`code`, `color_name`, `remaining_weight_grams`), the
catalog color they match (`filament_id`, `color_id`: the brand's product by its words, nearest color within
reach), and the slot's `place` (`id`, `name` and, in an AMS, `position`), each `null` when there is none. A slot's
details on the Printers dashboard use it to read "Position 3 · H2D A", to name its spool or offer Add this spool,
which opens `/filament/spools/new?printer={id}&slot=…` filled in from the slot. When you have spools of the
slot's catalog color without an RFID tag, that page first asks which of them it is, since a spool added by hand
has none.

A tag is linked only while Machines confirms that the slot is attached, loaded and reporting that tag,
whether a spool is added with it or it is linked to one you have; otherwise the link answers 409, as it does for a
tag another spool has. `GET /api/filament/rfid-tags/unlinked` lists the slots whose tag no spool has (`printer`,
`unit_id` and `slot` or `holder`, `kind`, `value`, `place`, `position`, `filament` and `brand`), in the order of
Places. `GET /api/filament/spools/untagged` lists your spools in use without an RFID tag (`code`, `color_id`,
`name`, `place` and `remaining_grams`). `POST /api/filament/spools/{code}/rfid-tag` takes the same tag and slot as
`rfid_tag` and links it to a spool in use that has no RFID tag, recording `tag_added`; it answers the spool.
`DELETE /api/filament/spools/{code}/tags/{id}` removes an NFC or RFID tag and records `tag_removed`, so the
spool's history keeps it. The rules are in `crates/filament/src/spool.rs` and `spool_change.rs`, and the tables in
`apps/filament/service/migrations/`.

`prism3d` mounts Filament in the Workshop with its own database. Compose and
Helm run `prism3d migrate` in `workshop-schema` to prepare the owners in that
process without starting a server or opening printer connections. Standalone
Filament runs the [same inventory migrations](../../apps/filament/service/migrations/README.md)
at startup. Projects and its Storage registry migrate independently.

Through the [Machines–Filament contracts](machines-filament-cutover.md),
Machines publishes positions, retained occupancy, AMS drying intervals and
usage revisions. Filament applies them and advances its checkpoint in the
same local transaction. Filament alone writes spool inventory and moves local
history on replacement; Machines job records are not rewritten.

The Spoolman-compatible API at `/spoolman` admits only the addresses on its allowlist (ADR 0014), which Settings lists and changes whether or not sign-in is required. `GET /api/filament/spoolman/addresses` answers `addresses`, oldest first, each with its `id`, `network` (one address bare, a range with its prefix), `name`, `created_at` and `last_request_at`. `POST` takes `network`, an IPv4 or IPv6 address or a CIDR range whose host bits are cleared, and `name`, up to 80 characters; it answers 201 with the entry, 422 for a malformed address or a missing name, and 409 when the entry would overlap another, naming it. `DELETE /api/filament/spoolman/addresses/{id}` answers 204, or 404. The proxy sets `X-Prism3D-Client-Address` on every `/spoolman` request to the address it came from, replacing any the caller sent, and `X-Prism3D-Forwarded-For` to the `X-Forwarded-For` the caller sent; the filament service trusts no other header for it, and follows `X-Prism3D-Forwarded-For` only through trusted proxies (below). A request without that header, from an address no entry covers, or with an `Origin` header is refused with 403 and Spoolman's `{"message": …}`; an admitted request notes its entry's `last_request_at`. `GET /spoolman/api/v1/spool` lists the spools not removed, oldest first, as Spoolman spools, with the count in `x-total-count`; used-up ones only with `allow_archived`. `GET /spoolman/api/v1/spool/{spool_id}` reads one by its number, used up or removed too. A spool's `id` is its number. Its filament and vendor have numbers of their own, given the first time Spoolman's shape shows them and kept: spools whose shown values match (color, brand, name, material, hexes, diameter, density, weights and lowest temperatures) share a filament number, and a brand keeps one vendor number whatever its case. A Spoolman filament needs a diameter and a density, so a spool missing either (or with one that is not positive, or with no filament values at all) is left out of the list, and reading it answers 404 saying what to add. `PUT /spoolman/api/v1/spool/{spool_id}/use` takes `use_weight` grams or `use_length` millimeters off the spool through the public API's usage report, with no print and no report id; the `usage_reported` history entry names the allowlist entry as `spoolman` and has no `client`. It answers the spool, 400 for both amounts, neither, or one not more than 0 g, 409 for a used-up spool, and 404 for a spool not shown, taking nothing off. `PUT .../measure` takes the gross `weight` and weighs the spool through the same weighing as the app, which takes the empty spool off. `POST /spoolman/api/v1/spool` adds a spool of a `filament_id`: the spool that filament is shown from (one in use first, then the newest) is found, and the new one is added like it through `add_spools`, linked to its color with its edits kept (`like`), or for a custom filament starting from its values; 400 for a filament no spool shows. `PATCH /spoolman/api/v1/spool/{spool_id}` reads and checks everything first, then brings a used-up spool back (`archived: false`, which needs `remaining_weight` or `used_weight`), edits it as Edit does (`initial_weight`, `spool_weight`, `price` in the spool's own currency, `lot_nr`, `comment`), weighs it, moves it to the place named by `location` (case ignored; empty or null takes it out of every place; 400 for a name no place, or several, has), and marks it used up (`archived: true`). It refuses `filament_id`, `first_used`, `last_used` and `extra` with 400, unless they only repeat what the spool shows. `DELETE` deletes a spool through the app's delete with no replacement, 409 when it has prints, drying or job records. `POST .../tag` links an NFC tag, its UID kept without separators and in capitals, 409 with the holder's `spool_id` when another spool has it; `DELETE .../tag/{uid}` takes one off, 400 for the spool's own label. `GET /filament` and `/vendor` list what the spools not removed show, by number; `GET /filament/{id}` and `/vendor/{id}` read any number ever given. Creating, changing or deleting either is refused. `/info` answers Spoolman 0.27.1, `/health` `healthy`, `/location` and the `locations` setting the places' names in the Places page's order, `/field/{entity_type}` an empty list, and `currency` and `round_prices` Spoolman's defaults, not set; any other setting answers 404. The same two spool read paths are websockets when asked to upgrade: each sends `added`, `updated` or `deleted` for the spools the change stream names (ADR 0020), all of them or the one, and answers any text with `{"status":"healthy"}`. A spool with only `added` in its history is `added`, and a removed one `deleted`. `/filament`, `/vendor` and the root, `/spoolman/api/v1/`, are websockets too: they send `added` for a filament or vendor a changed spool shows whose number was given after the websocket opened, and the root also sends every spool event; `/filament/{id}` and `/vendor/{id}` send nothing. The allowlist is checked again every minute while one is open, without touching `last_request_at`. A websocket that can't tell which spools changed, falls behind, or can't read them closes, so the client reconnects and reads again. A Spoolman route Prism3D does not serve answers 404 in Spoolman's shape.
[Connecting Moonraker, OctoPrint or Home Assistant](https://prism3d.app/docs/filament/spoolman-clients/) covers setup.

### Holding and assigning stock

**Holding** is the in-stock `not_placed` list, not a physical place with a code. The app sends `{"place":null}` for a move there, or `{"to":{"place":null}}` as the destination on receipt or an arrived invoice. A spool on order stays outside stock until receipt. Shelves and cabinets default to 1 × 1, which hides coordinates without discarding an existing first spot. **In dryers** counts physical placements, not drying events.

Places uses the same move and RFID-link writes as a spool page. An unclaimed tag is included as `rfid_tag` on the `reported` spot, even if the spool there matches its color. A different RFID tag rules out the previous tagged occupant; only a known tag can identify a replacement automatically. A person can confirm the move without linking the tag. If they link it, the service verifies the loaded slot, links the tag and places the spool in one transaction, even if the report was processed earlier. The same rule applies when adding a spool with a tag.

An AMS or external holder has `readings` for its attached, reporting positions, independent of the spools recorded there. A reading identifies the `position` (null on a holder), `loaded`, `material`, `color`, `remaining` percentage, `linked_code` if a known RFID tag was read, and `seen_at`. A loaded position can have no details. Only a real empty report means empty; a holder without a sensor has no reading. The printer card and Places both use `printers.status = 'unavailable'` for offline, not `offline_since`, which remains set after recovery.

For a printer without a filament sensor, **Places** determines what the printer card shows. The card reads `placed` from `/api/filament/printer-slot` for the local printer ID and holder, and refreshes on inventory changes. An assigned spool's grams are inventory weight, not a printer estimate. Neither assignment nor removal sends a command to the printer.

An external holder is `attached` when its printer still reports it, including a holder that cannot report its contents, or when it is the default holder of a printer with no positions. Re-adding a printer creates a new ID. A former holder stays visible while it has stock, but is not a destination. Use **Move to printer…** on the former holder to choose a current manual holder; the transfer checks `expected.from_place` and the destination's occupants. Similar names are not evidence of identity.

The picker sends `expected: {place, occupants, seen_at}` (place code, spool
codes in stock order, and the report time when available) and the opaque
`X-Filament-Placement-Review` from the same private screen read. The writes
check the current Host grant, exact machine evidence, and owner-recorded
occupants through commit. A stale review returns 409 and must be reopened; the
screen does not retry the write. A percentage update refreshes the display but
does not change placement evidence, replay a move, or overwrite inventory
grams. A displaced spool keeps its home. These actions never operate a printer.

Existing printer position reports gain their percentages on the next successful poll.

## AI provider

The sign-in host mounts `prism3d-ai` at `/api/ai/*`: `prism3d` in the bundle, `filament-service` in a [self-hosted installation](../../deploy/alpha/filament-standalone.md#optional-settings-key-for-ai-providers) or under [Supervisor ingress](workshop-permissions.md#home-assistant-app). AI settings live in the Host database, not the Filament database. Each installation uses its own profiles and settings key. A fresh Host does not copy connections or preferences. Only the workshop checks Prusa grants when replacing its key.

Use **General → AI providers** for connections and **Filament → Invoice reading** for model choices. A Guest may not use either API. Members and Admins can manage their own connections and choose models from those or a shared local service. Only Admins can add, change or remove shared services. Vendor parsers run before any model. Leaving the import for Settings discards the file; choose it again after setup.

A shared local service must resolve exclusively to private addresses on every connection, even over HTTPS. A public or mixed DNS result refuses the request with `not_local` before the service receives any data. Changing a provider address invalidates outstanding model choices, including a choice read just before the address changed.

Each profile connects its own AI providers, as many as it needs ([ADR 0027](../adr/0027-one-ai-provider.md)). A key is sealed for its profile and connection. The only shared connection is an OpenAI-compatible server at a confirmed host on your network with no key, such as a household Ollama (`shared`). An edit cannot change who may use a connection: create a separate connection instead. A provider is only the connection: its kind, its address for an OpenAI-compatible server, and its key. Choosing a model is a personal preference.

`GET /api/ai/providers` answers `providers` the caller may use, in the order they were added, each with its `id`, and `keeps_keys`, whether the server can keep a key. `POST /api/ai/providers` connects one and answers 201 with it, or 409 when the caller, or the workshop for a shared one, already has the same kind at the same address. Another profile's connection answers 404 on every route, as if it did not exist. `PUT /api/ai/providers/{id}` takes the same form without `kind`, which is fixed when a provider is connected, and with `revision`, the `updated_at` the form was read with. An edit from an older read answers 409 with the code `provider_changed` and saves nothing, so it never undoes a change it did not see. `DELETE /api/ai/providers/{id}` answers 204, or 404. Every route needs a signed-in profile, and none answers a key: only whether one is saved (`has_key`).

A key is sealed with the deployment's **settings key** before it is stored. `PRISM3D_SETTINGS_KEY_FILE` names a file holding 64 hex digits. A named file that is missing or holds anything else stops the start. Without the variable, keys cannot be saved, but an OpenAI-compatible server that takes none still can. Only the workshop image's entrypoint generates a missing file, kept on the `prism3d_settings` volume by `compose.yaml`. Standalone Filament uses an optional read-only secret instead. The database keeps a value only the settings key opens. If a different key is mounted while credentials are saved, the host logs the mismatch and refuses to save new keys until the right file is restored and the host restarted. Each save that seals a key checks again, so a second server running with another settings key, such as one started mid-rollout, saves no key either. With no key saved, a new settings key simply replaces the old one.

Provider operations that cannot store or open a credential because of the settings key return 409 with `code: no_settings_key`. This is distinct from a duplicate connection or an outdated edit. Invoice reading keeps its existing `no_settings_key` result and indicates whether a backup model remains.

When the old file is lost for good, start once with `PRISM3D_SETTINGS_KEY_REPLACE=true`. Stop every other Prism3D on the same database first, and start them again only with the new file. One still running with the old key could connect a provider just before the replacement, and the replacement would then remove it. With Compose, `PRISM3D_SETTINGS_KEY_REPLACE=true docker compose up -d prism3d` passes it in for that start. Prism3D then adopts the new settings key and removes every provider whose key it cannot open, OpenAI-compatible ones included; those providers are then connected again. Afterwards run `docker compose up -d prism3d` without it, which starts Prism3D with the variable empty. Unset it afterwards in any other deployment; it does nothing while the settings key is current, but left set it would also remove providers if the wrong file were mounted later.

An OpenAI-compatible server on your network (a name without a dot, a `.local`, `.lan`, `.internal` or `.home.arpa` name, or a private address) is saved only once its host is confirmed, and only such a host may use plain HTTP. A change without a key keeps the saved one while the address stays.

Connecting or changing a provider checks it first: Prism3D asks the provider for its list of models with the key it would keep, as Open WebUI's Verify Connection does, and keeps nothing from the answer. Nothing is saved unless the provider answers. A change without a new key is checked with the saved key; if another change saves or moves the provider meanwhile, it answers 409 `provider_changed` and saves nothing. `GET /api/ai/providers/{id}/models` lists a connected provider's models with its saved key, for choosing a model; 409 when this server cannot open that key. It answers `models`, each with its `id` and `name`, in the provider's own order and not sorted by what they read. A failed check or list answers `502` with a `code` the screen shows: `unreachable`, `timeout`, `redirect`, `private_address`, `public_http`, `key_refused`, `provider_error` or `answer`. An address is resolved once and only that address is connected to; one not on the network may not lead to a private address, and plain HTTP goes only to private addresses, so a confirmed name that resolves to a public one is not contacted. A redirect is followed only on the same scheme, host and port, and every answer is capped at 8 MiB and 30 seconds. Tests reach a fake provider, never a live one.

Each person's invoice models are their own. `GET /api/ai/models/invoice` answers `preferred` and `backup`, each null or the `kind`, `address`, `shared` and `model` chosen, with `provider`, the connection it is on. A choice is only ever made on, and served by, a connection the caller may use: their own or the workshop's shared service, never another profile's. `PUT` takes `preferred` and `backup`, each null to clear it or `{provider, model}` naming a provider the caller may use by id; a role left out keeps its choice. A backup with no preferred model becomes the preferred one, the same model twice is refused (422), and so is a provider that is not connected. `ai_model_choices` references the connection: removing it, or moving it to another address, removes the choices on it for everyone, and a remaining backup becomes the preferred model.

A file no parser reads is read with the person's model. `POST /api/ai/invoices/read?model=preferred` (or `backup`) takes the file as `application/octet-stream`, at most 16 MiB, and uses only the caller's own choice for that role. Before it is sent, a photo larger than 2000 px on its long side or 4 MiB is turned upright and scaled to fit 2000 px as a JPEG; a PDF or email is sent as its text, and a PDF with none, such as a scan, as itself, to the providers that take PDFs (Anthropic, OpenAI, ChatGPT and Gemini). Each provider is asked in its own way for an answer in one JSON schema (`crates/filament/src/invoice/ai/`): Anthropic's Messages, OpenAI's Responses, ChatGPT's Responses streamed and unstored as its plan requires, Gemini's `generateContent`, and chat completions for xAI and OpenAI-compatible servers; a model is given ten times the usual 30 seconds. It answers 200 with `found`, what the model found, which the page sends as JSON to `POST /api/filament/invoices/review/found` for the same review a parsed file gets (with `vendor` null). 422 with `code` `no_purchase` or `no_items` means the model read the file and found no invoice, and the backup is not asked. 409 `no_model` means there is no such choice. A failure is 502 with a `code`, the ones above or `file_refused` (the model did not take the file), `unreadable_answer`, `usage_limit`, `plan_not_shared` or `sign_in_again`, and `backup`, whether a backup is left to try. The file is never stored or logged.

`POST /api/ai/chatgpt/sign-in/finish` answers 422 with `code: wrong_address` when the pasted address is incomplete or is not the expected callback. The explanation still tells the person what to paste. An expired or refused sign-in retains its 502 response with `sign_in_expired` or `sign_in_refused`. None of these responses saves a connection.

## Walkthrough

Trusted proxies (ADR 0025) are the proxies in front of the bundled one whose forwarding is believed, for the Spoolman-compatible API and the public filament API. Settings lists and changes them whether or not sign-in is required. `GET /api/filament/trusted-proxies` answers `proxies`, oldest first and those added together by address, each with its `id`, `network`, `name`, `created_at` and `last_forwarded_at`, and `seen_from`, the address the bundled proxy saw this request come from (null without one). `POST` takes `network` and `name` as the allowlist does, and answers 201, 422, or 409 when the proxy would overlap another trusted proxy or an allowlist entry, naming it; the allowlist refuses an entry overlapping a trusted proxy the same way, and a database trigger keeps the two apart. `DELETE /api/filament/trusted-proxies/{id}` answers 204, or 404. `POST /api/filament/trusted-proxies/tailscale-serve` trusts `127.0.0.1` and `::1`, named Tailscale serve, in one transaction: one already covered by a trusted proxy is left as it is, and when either overlaps an allowlist entry neither is added and it answers 409. It answers 201 with the `proxies` it added. Settings shows proxies that share a name as one row and removes them together.
`deploy/compose/tailscale.yaml` adds the Tailscale container, whose network the bundled proxy shares ([the guide](https://prism3d.app/docs/help/tailscale/)).
A request's caller is found by starting at `X-Prism3D-Client-Address` and, while that address is a trusted proxy, stepping back one hop from the right of `X-Prism3D-Forwarded-For`; a malformed hop leaves no caller, and a trusted proxy that forwards nothing is the caller itself. Each proxy stepped through notes `last_forwarded_at`. The public API notes each authenticated request's `last_request_at` and caller (`last_address`) on its client, which Settings shows. The code is in `apps/filament/service/src/caller_address.rs`.

Tailscale in Settings (ADR 0025) offers tailnet devices to the Spoolman allowlist by name. `PUT /api/filament/tailscale` takes `secret`, an API access token, or an OAuth client's secret with its `client_id`; it reads the tailnet with it first and saves it only if Tailscale accepts it, answering 422 with Tailscale's reason otherwise. The secret is never answered back. `GET /api/filament/tailscale` answers `connection`: null without one, else its `kind` (`access_token` or `oauth_client`), `saved_at`, `tailnet` (such as `example-tailnet.ts.net`), `read_at`, `read_failure` and the count of `devices`; it reads the tailnet again first when it was last asked over 30 seconds ago, and the service reads it every five minutes while a credential is saved. `DELETE` forgets the credential and the devices. `GET /api/filament/tailscale/devices` lists the devices on the tailnet by name, each with its `id`, `os`, `addresses`, `online`, `last_seen` and `listed_as`, or 404 without a credential. `POST /api/filament/spoolman/addresses/tailnet` takes a `device` id and adds an entry for each of its addresses, named for it and carrying `tailnet_device`; 404 for a device not on the tailnet, and 409 when it is listed already or an address overlaps an entry or a trusted proxy. Each read moves a followed device's entries to its current addresses and name, leaving out an address something else already covers. A device missing from a read is marked gone, and its entries stay at its last addresses with `device_gone_since`. Forgetting the credential leaves them as ordinary entries. `TAILSCALE_API_URL` points the service at another API, as the tests do. The code is in `apps/filament/service/src/tailscale.rs`. Settings shows a Tailscale section after Trusted proxies, and the allowlist offers Add from tailnet while a credential is saved; the Tailscale section announces a `prism3d:tailscale` window event whenever its credential or read may have changed, and the allowlist reads its devices and entries again on it.

Network overlaps in these Settings APIs return 409 with `error` and a `code` naming the blocking list: `trusted_proxy_overlap` or `spoolman_address_overlap`. The `overlap` object identifies the existing entry's `name` and `network`, the `requested_network`, and whether the existing network `covers` it. If the entry was removed before the service could look it up, `overlap` is null; the write is still refused.

When Tailscale cannot read the tailnet during a save, the 422 response keeps its explanation and adds `code`: `tailscale_credential_refused`, `tailscale_unreachable`, `tailscale_invalid_reply`, or `tailscale_upstream_error`. A failed refresh leaves the last successful device list intact and reports the same code as `connection.read_failure_code`, alongside `read_failure`. On upgrade an older explanation can have no code. A successful read clears both fields.

`docker compose up --build` starts Prism3D with mounted Filament and an independent SQLite file for each installed owner. Projects is a separate service. Open <http://localhost:8080> at `localhost`: browsers offer passkeys there, never at `127.0.0.1`. Only the proxy's port is published. It sends `/filament`, `/api/filament/*` and `/spoolman/*` to Prism3D's private Unix socket. Host checks the session inside Prism3D for human requests, so Caddy doesn't run a separate authorization request or forward identity. Address-based integrations accept Caddy's overwritten client-address headers only on the socket. Projects keeps its own HTTP upstream and forward-auth. Host routes and health probes still use TCP. See the [Caddyfile](../../deploy/charts/prism3d/Caddyfile) and [deployment guide](../../deploy/alpha/deployment.md).

`docker compose down -v` removes the containers and persistent data. Nothing is mocked. A printer is reached at the address you type. Use `host.docker.internal` when that printer is on this machine. **Require sign-in** starts off. Guests can monitor Printers and Filament; Settings always requires a profile. An Admin can require sign-in at an address where browsers offer passkeys.

Use the startup code to [make the first Admin](https://prism3d.app/docs/help/first-sign-in/). Admins invite Members in Settings → People. Device and [recovery codes](workshop-permissions.md#recovery) are personal, not invitations. A provider is optional, and listed in a providers file that a `compose.override.yaml` mounts ([list sign-in providers](https://prism3d.app/docs/help/sign-in-providers/)). Admins can view that configuration in Settings but cannot edit it there. Listing a provider does not turn Require sign-in on. This stack is separate from the disposable databases used by `cargo test`.

`e2e/run.sh` starts the same Compose file with `e2e/compose.yaml` added, under a new project name and on unused ports, so it does not reuse, block or delete a workshop you already started ([browser sandboxes](ci.md#browser-sandboxes)). That extra file serves the Mock Service Worker handlers for Playwright. Global setup turns Require sign-in on and sets up the workshop using the code from Prism3D's log. The scenarios sign in, add fixture printers and reach the mounted Filament routes through the proxy. Add the next scenario beside those as the product grows.

## Authority

Reading and editing this checkout is not permission to contact a live printer, Home Assistant, RustFS, CloudNativePG, or the Aurora cluster. Those actions need an explicit target and an explicit yes.

Do not commit credentials, access codes, tokens, or a dump of a private workshop. Do not copy PrintBuddy or Bambuddy source into this tree. Use those programs to learn behavior, then write Prism3D's own code. The license is the [GNU AGPL v3 or later](../../LICENSE), recorded in [ADR 0002](../adr/0002-agpl.md).

## Decisions

A decision that constrains later code becomes an [ADR](../adr/README.md). A rule about what a person sees or does in the workshop goes in [design mandates](../design/README.md). Neither file is a backlog. The backlog is the GitHub Project.

This repository does not use BMad.
