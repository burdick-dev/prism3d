# Library intake contract

Target behavior for [#33](https://github.com/burdick-dev/prism3d/issues/33). The [local design API](README.md#start-a-project-with-a-local-design) and [grouped imports](README.md#import-a-reviewed-group-of-local-designs) accept files with or without [credit](README.md#per-revision-credit). See [ADR 0023](../adr/0023-project-app.md#library-intake-and-per-revision-attribution) and [ADR 0024](../adr/0024-model-connectors.md#listing-links-are-not-download-requests).

## What is being imported?

Suppose a person designed `bracket.FCStd`, exported `bracket.step` and `bracket.stl`, then received two 3MF print profiles for that bracket. They can keep **one project, one model, five logical files**. The two profiles may have different authors and licenses. A replacement for the first profile can become revision 2 of that file without changing the second profile or advancing a My Designs reference to revision 1.

| Person's decision | Stored result | Never infer |
| --- | --- | --- |
| Keep a listing for later | Private saved address in My Designs; no project, revision, file or remote preview | Permission to fetch or store a model |
| Start a project | New writer-private project, its first file and revision, and one Library entry | A listing URL, a printer or a print request |
| Add a representation or alternate profile | New file with its own first revision, at project level or in a chosen model | An edit parent or conversion from a matching stem |
| Update a file | New revision of the chosen file from an explicit compatible parent, even on an older branch | The latest save as parent |
| Record a conversion or arrangement | Exact input revision IDs, separate from the edit parent | That a sibling file or the parent's inputs were used |
| [Start from an existing save](README.md#start-from-a-saved-revision) | New history with an origin pointing to that exact revision; preserve required credit | Continuing membership in the source project |

An authorized copy between projects must remain readable from the destination's own storage after a move. Reuse blobs within a location, not membership or receipts. A source ID is never a download capability. Do not silently substitute a rebuilt legacy archive for an unavailable original.

## First file without a listing

For `bracket.step`, the person chooses the file and destination. The service creates the project, writer membership, initial model, one `exchange` file and its first immutable revision. Keep the original name, byte length and digest. There is no listing, 3MF manifest, plate count, connector or implied license. A missing title can fall back to the filename stem. An absent URL is null, not an empty link or a local filesystem path. If supplied, it must be an HTTP or HTTPS address without credentials.

The result must be a normal Library project: searchable by title, downloadable byte for byte, movable, eligible for snapshots and available to My Designs by exact revision ID. Adding `bracket.stl` later creates another file. Only a person's explicit choice records the STEP revision as its input. These operations need neither a Discover key nor a printer service.

## Community handoff

Discover searches through the configured web provider. Neither community has a direct connector or a partner storage grant in Prism3D. The person opens the listing, signs in there and uses the site's own download control. Library accepts a completed file, not an account, a download URL to resolve or access to a Downloads folder.

| Source | What the browser keeps | Boundary |
| --- | --- | --- |
| MakerWorld | A numeric `#profileId-…` on a model link distinguishes search results. `listing_profile_id` labels the link only. | [Terms of Use §§4, 5 and 9](https://makerworld.com/en/user-agreement): no automated site access, page extraction or replication of the catalog. Check rights for the particular design and profile. |
| Printables | The listing path and query, including a link to the model's files when supplied. | [PRUSA general terms §9](https://www.prusa3d.com/page/general-terms-and-conditions-of-use-of-the-prusa-websites_231226/) and [Printables §§2.3, 2.6](https://www.prusa3d.com/page/terms-of-service-of-printables-com_231249/): no extraction or direct retrieval integration. The creator's license governs the file. |

Keep other fragments out of search result identity. A listing is not proof of a file's contents or permission to store it. Preserve the selected URL as supplied credit, read embedded claims separately and never promote a search title, excerpt or profile number to credit. Only Brave's served previews qualify as remote images. A private My Designs bookmark stores text without a preview.

Before enabling any direct operation, record written authorization, the account and operation it covers, credit requirements and retention/deletion limits under [ADR 0024](../adr/0024-model-connectors.md#listing-links-are-not-download-requests). An integration for another app doesn't qualify. Keep the [optional companion](https://github.com/burdick-dev/prism3d/issues/300) separate.

## Before transferring bytes

1. **Choose the source.** Device files stay on the device during local review. An Inbox item is already on the server; identify it by the authorized Inbox, name and version, not a path. An existing save is identified by project and revision. A listing URL is optional attribution, never file input.
2. **Review the grouping.** Give each selected entry a stable identity independent of its name, bytes and position. Show the destination project, model if any, file action and exact parent for each update. Make the initial file explicit for a new multi-file project. Suggestions do not authorize a merge. Split different destination projects into independently confirmed imports.
3. **Confirm where to save.** Identify what leaves the device, where the files will go and who can access them. A bookmark stores a link, not a file. No silent upload, fallback location or partial import. Saving confirms the selection and destination, not ownership or licensing terms.

### Transition from immediate 3MF uploads

Discover results and Library use the same file and Inbox review. Dropping or choosing files starts local review. Keep the listing and optional credit available while selecting placement. Transfer begins with **Save to Library**. A saved-revision start sends only the selected IDs, generations, storage bindings and name. Use the same behavior in bundled and standalone deployments. Verify the service's access checks independently of the UI.

## Commit and retry

- **Validate before publication.** Use the authenticated profile, not an owner in the payload. Bind the attempt to that profile and the reviewed destination. Verify write access, source access, exact parents, model membership, destination binding and relevant generation. A changed session or destination requires fresh review.
- **Stream originals.** Spool inputs to temporary files. Bound concurrency, transfer time and archive expansion, not the original file size. Treat native files as attachments, not executable content. Keep 3MF package validation and the part manifest in addition to the original bytes. Never retry an invalid 3MF as an opaque file.
- **Validate a ZIP as a bundle, not a 3MF.** Bound member count, aggregate expanded bytes, path depth and processing time. Check actual reads, not only declared sizes. Reject unsafe paths, traversal, links, special files, ambiguous names, collisions after normalization and unsupported nested bundles. Validate the whole selection before durable writes. A selected 3MF is subject to its own checks and the aggregate expansion budget. Never extract into a working directory. Preserve the exact bytes of each member and record its bundle and entry identity.
- **Commit one result.** Verify staged originals and required parts at the selected location. Recheck access and project state at commit. In one database transaction publish the selected histories, attribution and receipt. Readers see all or none. Only publish working files from committed state. An interrupted publication is not a reason to create a second import. Unreferenced staged data is not a Library entry or permission to delete shared content.
- **Replay the intent, not the bytes.** Bind a new intake request ID to the reviewed inputs, destinations, original digests or immutable source versions, attribution and actions. A matching retry returns the original project ID and each entry's file and revision IDs after checking current access, even if the Inbox item is gone. A different intent under the same ID conflicts. Concurrent submissions must converge on one receipt. An intentional second import uses a new ID. Reject changes to an uncertain attempt until its outcome is known.

## Attribution that survives later work

Keep the acquisition method and time, saving profile, listing or source revision when known, design creator, print-profile author and license text or link. Record the source of each claim: user, embedded metadata or an authorized provider. Keep original claims when someone supplies a correction. Never infer authorship from the saving profile.

Follow edit parents and exact inputs for credit. Capture attribution with snapshots and preserve it on restore, including remapped dependencies. License text is optional information, never an action gate. Include credit in the export, not private records, credentials or unrelated project data. Removing a bookmark or changing a display link does not remove attribution.

## Where origins are written

| Ingress or change | Recorded origin and lineage |
| --- | --- |
| Listing import (browser or Inbox), first local design, first attributed import | `manual_import`, `own_design`, or `attributed_import`, respectively; listing and acquisition method are separate facts. |
| Standalone print upload; explicit attachment to Library | The private artifact records `device`. The attached `local_upload` revision records its exact `source_artifact_id`, not a hash-based guess. |
| Direct save or reviewed group (local file or Inbox) | A group's chosen initial project file records `own_design` or `attributed_import` according to its reviewed basis. Other new files record `local_upload`; an edit of a saved revision records `parent` with the selected parent, not the latest revision. Explicit derivation inputs are separate from that parent. |
| Reviewed or policy-captured working-directory edit | `external`, with its saved parent where applicable and the reviewer or capture profile. |
| Start from a saved revision; restore a Library snapshot | A new history records `revision` with the authorized source revision. A restored history keeps the recorded origins, with local parent and input links remapped into the copy. |

Discovery bookmarks, My Designs entries, revision pins and location changes do not create or rewrite file revisions.

## Compatibility checks for implementers

| Existing boundary | Required behavior as intake expands |
| --- | --- |
| The original `POST /api/projects/library` requires a listing and a 3MF package for the first file | Apply the [reviewed intake transition](#transition-from-immediate-3mf-uploads) when replacing that flow. For a local first file, use the same staging and kind rules as later saves. Do not manufacture a URL, empty manifest or dummy 3MF. |
| The original `POST /api/projects/library` replays a committed `(profile_id, import_id)` even if the title changes | Preserve the original result through receipt lookup. Do not reinterpret an existing receipt as a different import or overwrite the original title. |
| `project_library` and the working-directory query use `project_imports` to find the initial save | Keep one presentation anchor per project. Do not insert one such row per member of a bundle. Distinguish an intake receipt listing all committed IDs from this anchor. |
| The file history response exposes the save origin and lineage, but the Library summary shows the first import's credit | Return the attribution for each revision to authorized members. Keep acquisition facts separate from the existing `parent` and `external` history semantics. Do not copy project defaults onto historical saves. |
| Migration `0014` adds `own_design` and allows snapshots without a listing | Keep existing origins valid, preserve legacy unknowns and support absent listing URLs throughout capture, restore, working manifests and export. Do not weaken the requirement for retained bytes or a valid legacy manifest. |
| Library presentation, search, cover, downloads and My Designs can encounter a native first file | Show the real kind and a safe fallback when no cover exists. Do not schedule package hydration for opaque files. Offer verified original downloads for native files, and rebuilt downloads only for packages with parts. |

Verify with a pre-upgrade Library and a fresh database, disposable object storage and a managed folder. Exercise the five-file example, two unrelated files with identical names or bytes, a changed destination, simultaneous retries, a lost response, revoked membership, an invalid final ZIP entry and a historical dependency with a legacy review. Check exact downloads before and after moving and restoring. In both deployments, verify that saving a reference sends no request to the source and importing creates neither a personal work item nor a production submission.
