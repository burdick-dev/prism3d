# Projects: navigation, personal work and storage

## Library and Workspace

Approved [desktop](https://www.figma.com/proto/E9YEKj0NUFqlP2XJBoXli2/Prism3D-Design?page-id=750-7467&node-id=750-7468&starting-point-node-id=750-7468&scaling=scale-down) and [phone](https://www.figma.com/proto/E9YEKj0NUFqlP2XJBoXli2/Prism3D-Design?page-id=750-7467&node-id=750-7469&starting-point-node-id=750-7469&scaling=scale-down) walkthroughs for [#363](https://github.com/prism3d-app/prism3d/issues/363). Use page 18 for destinations and personal work. The review guide, scenario switches and sample data are not product controls.

In Prism3D, use **Printers**, **Filament**, **Library**, **Workspace**, **Settings**, in that order on desktop and in the phone menu. Keep the workshop landing on Printers. [Library](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=750-7470) opens **Projects** with **Discover** alongside it. [Workspace](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=750-7512) opens **My Designs**. Show **Production Queue** alongside it only when the shared workflow is available. Keep configuration in Settings and open tools from the work they act on.

[Standalone Projects](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=750-7580) offers Library, Workspace and a Settings link to the [host-provided `/settings`](../development/README.md#projects-service), not a separate settings screen. Keep personal work, available preparation tools and downloads usable without the workshop. Omit fleet, physical inventory and dispatch controls rather than offering links that cannot work.

### Saved links and return paths

| Address | Destination |
| --- | --- |
| `/library` | Library → Projects |
| `/library/discover` | Library → Discover |
| `/library/import` | Import a project |
| `/library/{id}` | The requested project, not the list |
| `/workspace` | Workspace → My Designs |
| `/workspace/uploads` | Workspace → Print uploads |
| `/workspace/uploads/{id}` | The requested print upload, only for the person who uploaded it |

Keep `/projects`, `/projects/` and `/projects/discover` as Discover bookmarks. Existing `/projects/library` and `/projects/workspace` links, including imports and project details, still work. Use the short paths for new links. Explain on the sign-in screen that Library and Workspace need a profile even when the workshop is open, and offer a way back.

Check [saved links](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=750-7554) with direct loads, reload, Back and Forward. Mark the containing destination active, including on detail pages. Return a signed-out visitor to the requested destination after sign-in, even when the rest of the workshop is open. Do not turn an unavailable project into an unrelated Discover page. Restore selection, scroll position and focus to the invoking control when returning from a detail or cancelling an action. Test keyboard and phone navigation as well as pointer input.

### My Designs

- A full Library can coexist with [an empty personal list](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=750-7486). Offer **Add a design** and **Browse Library**. Opening or importing a project never adds work automatically.
- Start with an idea, a URL or **Add to My Designs** from Library. Saving a URL does not fetch it. Let a person distinguish multiple experiments on the same project by their own titles and notes. Make the selected model, revision or snapshot clear.
- Keep manual order independent of priority (**High**, **Normal**, **Low**). Editing priority must not move an item; moving it must not change its priority. Provide keyboard and touch controls that do not require dragging.
- On a [work item](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=750-7515), choose **Idea**, **Design**, **Preparing**, **Testing** or **Ready**. Allow skipping stages and going back. Keep notes, stage, optional printer type and material preferences, and resume context private. Preferences do not assign a machine or reserve a spool.
- Keep **Set aside** and **Resume** distinct from **Complete** and **Reopen**. All four actions and **Remove** affect only the personal item. A design can be ready for production without being complete.
- Resume the chosen work, not the latest project revision. If access has changed, show the reference as unavailable without displaying cached project details. Check this with two profiles sharing a project and after switching profiles.
- Show preparation progress in context when available. Do not add a separate workflow or slicing queue tab. Sending a plate to production is a separate choice from saving or completing a design and never starts the printer.

### Print uploads

[Print uploads](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1140-8916) lists a person's own sliced files, how long each stays, and why one can't be discarded. Discarding asks first and can be undone for 7 days. The frames also show actions that need features Projects doesn't have yet: **Choose plates & copies**, **View print** and printer names arrive with [#31](https://github.com/prism3d-app/prism3d/issues/31). Don't show them, or tell people to print or attach a file, before they work. The frames for turning automatic removal off don't apply, because the periods are fixed.

## Library intake beyond one 3MF

For [#33](https://github.com/prism3d-app/prism3d/issues/33), iterate on the [Library intake screens](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=783-12228) through the Prism3D Figma thread. Dropping or choosing files starts [review, not upload](../development/library-intake.md#transition-from-immediate-3mf-uploads), in both **Projects → Add to Library** and Discover results.

- A locally authored design can start without a community account, a source URL or a printer. A saved URL is a private reference, not a download. Keep **Open on site** separate from choosing a completed file.
- Before a transfer, show what leaves the device, where it will be stored and who can access it. Distinguish a device-only action from a server folder. Show file sizes as information, not a cutoff. Distinguish unpacking limits from incomplete downloads, malformed archives and storage errors.
- Show the proposed project and model grouping, original filenames, file kinds and exact parents. Make separate print profiles distinguishable from updates. Let people correct one decision without losing the rest. Never merge by name or content alone.
- Show creator, profile author and license per save, with the source of each value. Keep unknowns visible. A project summary must not imply one license covers every file.
- In revision and snapshot rows, keep user claims separate from embedded text. Do not load a link to display credit. License information is optional. Never ask for proof or disable an action because of a license.
- Make review, correction, cancellation and retry work with a keyboard and on a phone. Confirm the saved selection only after a receipt. See the [intake contract](../development/library-intake.md) for examples and failure cases.

## Discover search and model details

For [#426](https://github.com/prism3d-app/prism3d/issues/426), use the [desktop gallery](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=945-12116), [phone gallery](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=945-14740) and [walkthrough notes](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=953-13914).

- **Search with** picks one provider. **Search in** selects community sites. Keep the query, sites and current results when the provider changes; only Search submits the new selection. Label the results with the provider that answered. Load more and retry belong to that search, even after the controls change. Don't automatically spend credits.
- Show each distinct listing once, retaining MakerWorld profile links. Count loaded results, not a guessed total. Leave existing results visible when a later page fails.
- [Model details](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=960-14344) uses only the selected search result. Multiple trusted pictures have Previous, Next and a count; [one](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=962-14416) stands alone; [no picture](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=960-14458) needs neither an empty box nor an error. Preserve the query, scroll and keyboard focus on close.
- [Settings → Library](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=452-339) manages each hosted search key independently. The built-in default needs no key. Link to [Connected accounts](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=966-17978) in Settings → General for personal manufacturer and community sign-ins. When no integration is authorized, offer no sign-in action or credential field. Searching and the existing file handoff do not require a connected community account.

**From a saved revision** starts an independent project or model. Require an exact save, not a filename or the latest revision. Distinguish a missing original from a missing project. Keep the source unchanged. Show inherited credit even when the server no longer provides a source link.

## Review a Discover download

Discover import for [#33](https://github.com/prism3d-app/prism3d/issues/33) and storage locations following [#15](https://github.com/prism3d-app/prism3d/issues/15). For setup, see the [Library guide](https://prism3d.app/docs/projects/storage-locations/).

The [desktop dialog](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=632-6303) works with the existing bucket. It doesn't depend on additional locations, an Inbox, an extension or a desktop app.

1. **Import this model** keeps the result's title, preview, listing URL and excerpt in a dialog over the current search. The same click requests the listing in a separate browser window. A tab is fine. Keep a normal **Open MakerWorld** or **Open Printables** link in the dialog in case the window doesn't open. **Open on site** on the result is still just browsing.
2. The person signs in if necessary and downloads their chosen files **on the original site**. Projects neither embeds the site nor reads its page, session or downloads.
3. Back in the dialog, drop completed files from the browser's Downloads panel **if it supplies files**, or from the file manager. Offer **Choose files** on phones and by keyboard. Never ask for access to the Downloads directory.
4. Show the exact listing on the selected files. Let people edit or clear it per file. Review placement, optional credit and storage before **Save to Library**. The matching initial listing can provide fallback presentation after embedded 3MF details. Open the [saved project](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=632-6297) only after the service confirms the save.

### Recovery and checks

- Distinguish same-title MakerWorld results by the linked profile number when known. Keep it in the dialog and preserve the selected address on retry. Don't infer which file the person downloaded. For Printables, direct the person to the model's files rather than promising a profile or a 3MF.
- **Save a link only** opens a private My Designs draft. Pass the address and title in memory, never a gallery or credentials. In revision and snapshot credit, offer a return to that save's supplied listing, never to a guessed address or an embedded URL.
- Don't navigate on a drop. Reject links, folders, empty files and unsupported formats in place. A link is not permission to fetch a URL. Announce the problem and keep **Choose files** available.
- Keep the listing, files and destination after an interrupted transfer. Check the original receipt without replaying bytes. Only offer **Retry import** after a confirmed miss for the original profile. Never silently fall back to another location.
- Keep keyboard focus inside the dialog. Cancelling before upload or dismissing an error restores the search, scroll position and focus on the invoking result. Announce saving and errors. **Discover → Import 3MF** remains the manual listing path.
- Check a file drop and the chooser against the same import path, including a lost response and retry. With a real Firefox download on macOS, check what the Downloads panel actually supplies; a synthetic browser drop alone doesn't prove that handoff. Also check Finder, keyboard-only selection and a phone file picker.

## Downloads on the saved project

Keep both actions under **Files** for one revision, not two separate files. **Download original** returns the imported 3MF, including its ZIP metadata. Show the imported name, size and an expandable, copyable SHA-256. **Download 3MF** rebuilds the revision from its saved parts; explain that the file can differ from the import. For older imports without a retained archive, show only the rebuilt download. Never silently substitute the rebuild if the original is unavailable.

## Additional files and revisions

Keep one Library row per project. Count logical files, not revisions. Preserve the original 3MF and its attribution at the top of **Files**. Show the saved name and file kind for additional files. Make the parent of each edit explicit in the history so two edits from the same revision are distinguishable.

**Add file** creates a separate file even if its name or bytes match an existing file. **Save revision** starts from the chosen revision, never an implicit latest revision. Don't infer a parent from a filename. Let readers download earlier revisions. Only writers see save actions. Keep the selected file and save ID for retry after a lost response. Saving G-code does not start a print.

In those dialogs, keep the listing optional and specific to the selected download. Compare it locally with this project's saves, including older branches. Distinguish a matching name, listing and original bytes. Show the model and revision, distinguish duplicate labels and keep the chosen parent clear even if a different profile matches. Never silently switch actions, copy the parent's listing or transfer bytes to find matches. Keep the listing on an uncertain retry, but clear it if the person changes the selected file.

## Model groups and exact inputs

Show named models with their files, and a **Project files** group for unassigned items. Keep empty models available for new uploads. Let writers create and rename models and change a file's group without duplicating the file or changing history. The original 3MF remains downloadable and the project stays listed even if the file is unassigned.

Keep **From revision** (a previous save of this file) distinct from **Made from** (exact inputs from other files). Let members follow those links in either direction using **Used in**. Show the tool and settings when recorded. Do not silently choose the newest inputs. Let writers record a missing input set once, explaining that changes require another save.

## File browser and previews

Keep the cover and attribution above Files. Pair a searchable file index with model history on wide screens and stack them on small screens. Selection opens the most recent save without making it the parent of every future edit. Keep earlier saves reachable by their real revision numbers and indicate branch tips and pins. The size summary counts the latest files, not physical storage.

Folder grouping reflects the current server publication, not guessed paths or a directory listing. Keep model browsing and downloads available if paths cannot be verified. Never use a working path to fetch a preview.

Offer previews on request only. Show the saved name and revision, keyboard and pointer rotation for geometry, inert text for source and machine instructions, and a download fallback. Do not render untrusted markup or fetch linked resources. **Trace** follows the exact recorded inputs, distinguishes them from edit parents, and lets a reader follow direct outputs. Show unavailable references explicitly. History links must reveal and focus their targets across filtered views.

## Snapshots

Keep checkpoints beside Files. A snapshot covers the whole saved project, regardless of browser filters or the working directory's publication status. Show the name, notes, creator, time and release label. Keep selected files distinct from historical dependencies. Compare by file identity, not filename or content hash, and make the direction clear.

Readers can inspect, compare and download. Only writers can capture, mark a release or restore. Require an explicit choice to restore into a separate project. Explain which location it will use and leave the original open until the writer follows the link to the new project. Never offer in-place rollback or imply that marking a release publishes files.

## Working directory

Show the relative folder or bucket prefix beside the project's location, never server paths or credentials. Offer **Download project.json** for the last published state. Say whether publication is current, pending or unavailable. This status is not an external change scan. Distinguish in-place external edits from browser uploads, which use distinct names.

Only writers may prepare or retry. A blocked working copy is not a failed revision save: don't invite a duplicate upload or offer to overwrite an external file. When moving, discard the previous location's status and load the new binding.

## External changes

When a writer opens a project with a current publication, scan its working copies once. Offer **Scan again** and allow one follow-up for recent writes. Do not expose another person's unpublished paths to readers. Distinguish a successful empty scan from a blocked scan, and withdraw stale actions after a failure.

Show the relative path, size, change and base revision where known. Require a decision for each change unless a revision policy is due for a current, settled edit. A branch requires explicit acknowledgement that the newer revision is retained. Offer to restore missing copies, never to delete their history. A move suggestion must name both paths and preserve identity. Display **External edit**, not the name of the person who accepted the file, in history.

## Revision policies

For [#360](https://github.com/prism3d-app/prism3d/issues/360), use **Settings → Library → Project configuration → Revision policies**. The [desktop](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=452-339) and [phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=452-341) frames show the **Library** category; keep `/settings?category=projects` and omit preview-only controls.

In **Policy scope**, let signed-in members choose **Workshop** or a named storage location. For **Project**, require an explicit selection from projects the member can write to. Edit one file kind at a time, and show the target, effective rule and its source before **Save policy**. Project rules override location rules, which override workshop rules. **Reset policy** restores inheritance for that file kind. Never replace someone else's edit silently. Saving or resetting a policy must not start a scan or delete revisions.

Keep policy editing out of the Library list and project detail, including **Files**, on desktop and phone. Keep automatic-capture status, **Scan again**, manual review and manual saves in the project's **External changes** workflow, and keep **Pin** in revision history.

Default to manual capture, keeping everything and individual revisions. Explain automatic capture before saving and while it is active. Grouping history into sessions must preserve revision links and actions. Label retention as a preview, including which revisions fall outside the rule. Nothing disappears.

## Multiple workshop storage locations

In [Storage locations](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=451-422), each destination has a friendly name, type, availability and management action. A new workshop starts with **Workshop Library** (bundled RustFS). On upgrade, keep the existing destination and projects together, including externally configured buckets. Adding a location never requires an empty Library.

- **Add location** offers an S3-compatible bucket or a [server filesystem folder](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=451-424), including a mounted NAS. Choose from operator-configured roots, not a browser filesystem explorer. **Test and save** verifies access before adding the location. Keep the existing S3 credential replacement flow and respect deployment-managed settings.
- **Make default** changes the suggested destination for new projects only. Both imports show the [Save to choice](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=632-6310) before submission. With one location, show the name without a menu. With several, allow an override for this import. Mark unavailable locations and require an explicit available destination; don't silently change a choice already shown.
- Show the project's current location on its detail page. **Move project** [confirms the source and destination](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=632-6311). Copy and verify all retained revisions before switching. If verification fails, keep the original active and offer **Retry move**. A move doesn't create a new project or revision.
- A location that is the default or still has data or transfers depending on it cannot be removed. Explain what must change first. Changing a display name or rotating credentials doesn't redirect existing projects.

## Optional filesystem Inbox

An [Inbox](../../deploy/alpha/projects-library.md#set-up-an-optional-inbox) is an **input** for ordinary files, not a storage location. The operator grants access to a named folder to specific profiles or to the whole workshop. Without an accessible Inbox, the local workflows don't change.

**Choose from Inbox** opens a list of completed 3MF candidates. The user can refresh the list and choose a file. Both Discover and **Add to Library** review the selected version before **Save to Library**. A changed file requires a fresh selection.

The server reads only on request and never deletes, moves or edits Inbox files. It doesn't watch browser downloads or require an extension. See [storage rules](../adr/0023-project-app.md#multiple-storage-locations) and [source boundaries](../adr/0024-model-connectors.md#user-initiated-file-handoff).
