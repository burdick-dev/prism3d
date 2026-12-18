# Projects: import a download and choose where to keep it

Discover import for [#33](https://github.com/burdick-dev/prism3d/issues/33) and the proposed storage work that follows [#15](https://github.com/burdick-dev/prism3d/issues/15). For the shipping behavior, see the [Library setup guide](../guides/projects-library.md).

## First: drop one 3MF from Discover

The [desktop dialog](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=422-867) works with the existing bucket. It doesn't depend on additional locations, an Inbox, an extension or a desktop app.

1. **Import this model** keeps the result's title, preview, listing URL and excerpt in a dialog over the current search. The same click requests the listing in a separate browser window. A tab is fine. Keep a normal **Open MakerWorld** or **Open Printables** link in the dialog in case the window doesn't open. **Open on site** on the result is still just browsing.
2. The person signs in if necessary, chooses the print profile and downloads the 3MF **on the original site**. Projects neither embeds the site nor reads its page, session or downloads. The [in-app profile picker](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=414-803) is reserved for sources that support listing and retrieving files through a permitted connector.
3. Back in the dialog, check **Save to**, then drop the completed `.3mf` from the browser's Downloads panel **if it supplies a file**, or from the file manager. **Choose file** is always available, including [on phones](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=422-935) and by keyboard. Never ask for access to the Downloads directory. The local file stays on the device.
4. Dropping or choosing one valid file starts saving immediately. No second form or confirmation. Show the filename and destination while saving. Only show a percentage if upload progress is measurable. The project service validates the package and records the listing with the revision. Use embedded details first, the selected result second, and open the [saved project](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=406-793) only after the server confirms the save.

### Recovery and checks

- Don't navigate on a drop. Reject links, folders, multiple files, unsupported formats and files over the 64 MiB upload limit in place. A link is not permission to fetch a URL. Announce the problem and keep **Choose file** available.
- Keep the listing, file and destination after an interrupted transfer. **Retry import** repeats the same attempt, even if only the response was lost. Resolve an uncertain save before submitting a different file or destination. Never silently fall back to another location.
- Keep keyboard focus inside the dialog. Cancelling before upload or dismissing an error restores the search, scroll position and focus on the invoking result. Announce saving and errors. **Library → Import 3MF** remains the manual path for an unrelated file or custom attribution.
- Check a file drop and the chooser against the same import path, including a lost response and retry. With a real Firefox download on macOS, check what the Downloads panel actually supplies; a synthetic browser drop alone doesn't prove that handoff. Also check Finder, keyboard-only selection and a phone file picker.

## Next: multiple workshop storage locations

In [Storage locations](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=422-999), each destination has a friendly name, type, availability and management action. A new workshop starts with **Workshop Library** (bundled RustFS). On upgrade, keep the existing destination and projects together, including externally configured buckets. Adding a location never requires an empty Library.

- **Add location** offers an S3-compatible bucket or a [server filesystem folder](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=422-1043), including a mounted NAS. Choose from operator-configured roots, not a browser filesystem explorer. **Test and save** verifies access before adding the location. Keep the existing S3 credential replacement flow and respect deployment-managed settings.
- **Make default** changes the suggested destination for new projects only. Both imports show the [Save to choice](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=422-1067) before submission. With one location, show the name without a menu. With several, allow an override for this import. Mark unavailable locations and require an explicit available destination; don't silently change a choice already shown.
- Show the project's current location on its detail page. **Move project** [confirms the source and destination](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=422-1081). Copy and verify all retained revisions before switching. If verification fails, keep the original active and offer **Retry move**. A move doesn't create a new project or revision.
- A location that is the default or still has data or transfers depending on it cannot be removed. Explain what must change first. Changing a display name or rotating credentials doesn't redirect existing projects.

An Inbox would be a separate **input** for ordinary files, not a storage location or a prerequisite for drag-and-drop. No folder watching, local cleanup or extension permissions are part of these workflows. See [storage rules](../adr/0023-project-app.md#multiple-storage-locations) and [source boundaries](../adr/0024-model-connectors.md#user-initiated-file-handoff).
