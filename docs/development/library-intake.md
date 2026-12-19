# Library intake contract

Target behavior for [#33](https://github.com/burdick-dev/prism3d/issues/33). The [local design API](README.md#start-a-project-with-a-local-design) and [grouped imports](README.md#import-a-reviewed-group-of-local-designs) support self-authored designs. Grouped imports also support [per-entry declarations](README.md#per-revision-credit-and-permissions) for private storage. The new chooser and switch from immediate Discover uploads remain proposals. See [ADR 0023](../adr/0023-project-app.md#library-intake-and-per-revision-attribution) and [ADR 0024](../adr/0024-model-connectors.md#listing-links-are-not-download-requests).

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

For a locally authored `bracket.step`, the person confirms their own design, the destination and a project title. The service creates the project, writer membership, initial model, one `exchange` file and its first immutable revision. Keep the original name, byte length and digest. There is no listing, 3MF manifest, plate count, connector or implied license. A missing title can fall back to the filename stem. An absent URL is null, not an empty link or a local filesystem path. If supplied, it must be an HTTP or HTTPS address without credentials.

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
3. **Review the use.** Distinguish a bookmark, device-only processing where available, and transfer to managed storage. A server folder, even one mounted on the same computer, is managed storage. Identify the location, the people who can access it and any editable publication. Do not send file contents, embedded previews or rights evidence to a server to decide whether sending them is allowed.
4. **Confirm the exact selection.** If permission is unresolved or restricted for any entry, withhold the affected action. Let the person supply applicable evidence, remove the entry and review again, or choose a permitted alternative. No silent upload, fallback location or partial import. Recheck at the service; a client assertion that a check passed is not authority.

For example, permission to print personally is not evidence for hosting a copy in a shared workshop, distributing a ZIP, remixing, commercial use or production by another operator. Do not infer permission from a license label alone. Preserve unknowns and conflicts rather than choosing the most permissive claim.

### Transition from immediate 3MF uploads

Today Discover submits the selected 3MF immediately. The existing multipart request carries attribution, not a decision about permission to store the file. **Enabling reviewed intake changes compatibility for new writes.** Switch the service and the bundled and standalone clients together, after approval of the revised Discover flow.

- In Discover and manual import, choosing a file starts local review, not upload. A valid 3MF with no applicable evidence stays on the device. The person can supply evidence for the displayed use and destination or keep just the listing. For an Inbox item, do not copy it to managed storage while permission is unresolved.
- Require a service-checked review for every new import, including a single 3MF. Reject an unreviewed legacy request with an upgrade instruction before processing the file or copying an Inbox item. An old client may already have sent bytes; a server rejection cannot provide the client's pre-transfer safeguard. Do not fall back to that client or route.
- Keep existing projects and attribution intact. After checking current access, let the upgraded client look up a committed receipt by profile and import ID without resending bytes or reopening the Inbox. A missing receipt is not permission to retry an unreviewed upload.

Verify with the same valid 3MF through Discover, manual selection and a legacy request. Without evidence, assert no file transfer from either updated client and no new stored file or receipt through any path. With applicable evidence, confirm one save and recover its receipt after a lost response. A writer without evidence and a reader with evidence must both be unable to add a file to a shared project.

## Commit and retry

- **Validate before publication.** Use the authenticated profile, not an owner in the payload. Bind the attempt to that profile and the reviewed destination. Verify write access, source access, exact parents, model membership, destination binding and relevant generation. A changed session or destination requires fresh review.
- **Stage bounded inputs.** Reuse the existing exact-original staging path and 64 MiB per-file limit. Treat STL, OBJ, STEP and supported native CAD as attachments, not executable content. Keep the existing 3MF package validation and part manifest in addition to the original bytes. Never retry an invalid 3MF as an opaque file. A filename or extension alone cannot authorize a sliced plate for production.
- **Validate a ZIP as a bundle, not a 3MF.** Bound compressed input, member count, per-entry and aggregate expanded bytes, path depth and processing time. Enforce limits on actual reads, not only declared sizes. Reject unsafe or absolute paths, traversal, links, special files, ambiguous names, collisions after normalization and unsupported nested bundles. Validate the whole selection before durable writes. A selected 3MF is a package subject to its own checks and the aggregate budget. Never extract into a working directory. Preserve the exact bytes of each imported member and record its bundle and entry identity; retaining the enclosing ZIP is a separate storage choice.
- **Commit one result.** Verify staged originals and required parts at the selected location. Recheck access, rights and project state at commit. In one database transaction publish the selected histories, attribution and receipt. Readers see all or none. Only publish working files from committed state. An interrupted publication is not a reason to create a second import. Unreferenced staged data is not a Library entry or permission to delete shared content.
- **Replay the intent, not the bytes.** Bind a new intake request ID to the reviewed inputs, destinations, original digests or immutable source versions, attribution and actions. A matching retry returns the original project ID and each entry's file and revision IDs after checking current access, even if the Inbox item is gone. A different intent under the same ID conflicts. Concurrent submissions must converge on one receipt. An intentional second import uses a new ID. Reject changes to an uncertain attempt until its outcome is known.

## Attribution that survives later work

Keep the acquisition method and time, saving profile, listing or source revision when known, design creator, print-profile author, license text or link, and separately supplied rights evidence. Record the source of each claim: user, embedded metadata or an authorized provider. Keep the original claims when someone supplies a correction. Do not credit the saving profile by default or silently use a search excerpt as license evidence.

Follow edit parents and exact inputs for credit and restrictions. Capture the applicable facts with snapshots and preserve them on restore, including remapped dependencies. Recheck the full set for an export, including historical inputs not visible in the working set. Include required credit in the export, not private proof documents, credentials or unrelated project data. Removing a bookmark or changing a display link does not remove attribution.

## Compatibility checks for implementers

| Existing boundary | Required behavior as intake expands |
| --- | --- |
| The original `POST /api/projects/library` requires a listing and a 3MF package for the first file | Apply the [reviewed intake transition](#transition-from-immediate-3mf-uploads) when replacing that flow. For a local first file, use the same staging and kind rules as later saves. Do not manufacture a URL, empty manifest or dummy 3MF. |
| The original `POST /api/projects/library` replays a committed `(profile_id, import_id)` even if the title changes | Preserve the original result through receipt lookup. Do not reinterpret an existing receipt as a different import or overwrite the original title. |
| `project_library` and the working-directory query use `project_imports` to find the initial save | Keep one presentation anchor per project. Do not insert one such row per member of a bundle. Distinguish an intake receipt listing all committed IDs from this anchor. |
| The file history response exposes the save origin and lineage, but the Library summary shows the first import's credit | Return the attribution for each revision to authorized members. Keep acquisition facts separate from the existing `parent` and `external` history semantics. Do not copy project defaults onto historical saves. |
| Migration `0014` adds `own_design` and allows snapshots without a listing | Keep existing origins valid, preserve legacy unknowns and support absent listing URLs throughout capture, restore, working manifests and export. Do not weaken the requirement for retained bytes or a valid legacy manifest. |
| Library presentation, search, cover, downloads and My Designs can encounter a native first file | Show the real kind and a safe fallback when no cover exists. Do not schedule package hydration for opaque files. Offer verified original downloads for native files, and rebuilt downloads only for packages with parts. |

Verify with a pre-upgrade Library and a fresh database, disposable object storage and a managed folder. Exercise the five-file example, two unrelated files with identical names or bytes, a changed destination, simultaneous retries, a lost response, revoked membership, an invalid final ZIP entry and a restricted historical dependency. Check exact downloads before and after moving and restoring. In both bundled and standalone Projects, verify that saving a reference sends no request to the source and that importing creates neither a personal work item nor a production submission.
