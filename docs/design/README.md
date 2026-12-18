# Design mandates

These are rules for how the workshop behaves. The colors, type and logo are in [tokens.md](tokens.md); the Figma file they come from is linked there.

## The screen

The first screen lets a signed-in person connect a printer and watch it. Prism3D tries the connection before saving the printer, so a bad address does not leave an empty card. The screen then shows that printer and the job it is running.

The [Printers fleet view](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=280-103) starts at All printers, in order of Needs attention, Printing, Idle, then Offline, with names breaking ties. A status tile shows the whole-fleet count and filters to that status. Hide offline applies only to All printers. The Printing filter adds sorting by time left or estimated total duration, with unknown times last. Group by Printer model, Brand, or Location to show group headings, then use Only show to narrow to one group.

In the [compact fleet toolbar](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=316-277), the search hint sits below its field. On wide screens, grouping and sort share the search row so the result count and cards do not move when controls disappear. On narrow screens, the controls sit below the count. Group by hides when zero or one printer is shown, but an active group restriction can still be cleared. Find a printer matches names or models across the full fleet, including offline printers; clearing it restores the previous view.

The Snapmaker speaks Moonraker: an address, and an API key only when that printer has authorization turned on. The Prusa does not. It speaks PrusaLink on the local network, and Prusa Connect when the cloud account is used. Bambu keeps its own address, serial, and access code. Each protocol arrives with its own connection, and the screen gains that connect form when support for that protocol exists.

Power is shown with the printer. The spool is not filed here. The screen does not embed or query the service telemetry store. A person debugging the process uses that store separately.

The [printer-card icon design](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=320-1274) uses a shared bulb in the card and camera and transport icons for Pause and Resume. Icon-only actions have a spoken name and hover/focus help; Stop and plug power keep visible labels and their confirmations. A plug shows watts only when on and the reading is available; a meter without a plug switch is read-only. Wi-Fi retains its dBm reading, and an open-door warning retains its words. Cooling and Heating stay labeled, with a blue snowflake or an orange flame when selected.

Settings is its own route. The filament app is its own build on this origin. The phone opens it directly, and the shell can load it. The slicer and CAD are module-federation remotes. None of these is a separate site. WebAssembly is the slicer engine and the CAD kernel, not the page.

A finished job keeps the events worth remembering, such as started, paused, failed, finished, and filament used. It does not keep a temperature sample for every second. For the history graphs, the printer service keeps sampled readings for a limited time ([ADR 0013](../adr/0013-sampled-readings.md)).

## Starting a print

A person starts a print from a desktop slicer, which sends the job to the printer. Prism3D shows that print and offers the simple controls, such as lights. The screen is not the thing that has to originate the job.

An in-app slicer may also produce a file. It stores that file through Prism3D. The print workflow asks the printer service to upload it and start. The browser does not send the file straight to the printer.

## Filament

The catalog and the spool are different objects. The catalog is the published filament catalog bundled into the image (ADR 0018), built from the Open Filament Database and the sources merged into it: brand, material, color, temperatures, weights, a barcode when one exists, and a store link. The spool is the physical roll: what was paid, where it was bought, where it sits, and what remains.

A spool code opens that spool in the filament app. A location code files the spool in that place. Scanning does not open another site. The phone can read a QR code, and an Android phone can read an NFC tag. An iPhone tag reader is a native client of the same API.

A dryer is a place. Putting a spool there only changes where it sits. Drying is a separate entry: when, how hot, how long, and which spools were inside. A person can type that entry. An AMS writes the same kind of entry for the spools loaded in it, and a finished print reduces what remains. A live sale price is not part of this screen.

## Projects

The [Library guide](../guides/projects-library.md) covers the Discover dialog and Library's manual import form. Both [show the destination](projects.md#multiple-workshop-storage-locations) before saving.

An optional [filesystem Inbox](projects.md#optional-filesystem-inbox) lets either import use a completed 3MF on the server instead of uploading one from the browser.

[Drop a downloaded 3MF](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=422-836) keeps the selected listing in a dialog over Discover. Sign in, choose a print profile and download on the original site in a separate window or tab. Drop the completed file into Projects or use **Choose file**. Either starts the import, leaves the local copy alone and opens the saved project on success.

The [Library list and project detail](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=406-757) are different views. The list uses one thumbnail row per project. The detail puts the cover and attribution above Files and the description. Use the 3MF's display details when present, honoring title or attribution the person entered. Use the selected Discover result only to fill gaps. Unknown details stay absent; the page doesn't fetch the source listing, display raw embedded HTML, or modify the saved file.

[Settings → Projects → Storage locations](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=422-993) keeps bundled RustFS as the initial default. The workshop can add S3-compatible buckets and server filesystem locations even after the first import. Changing the default affects new projects only. **Move project** transfers an existing project and its revisions explicitly.

## Not on the screen yet

Virtual printers and tag placement are not part of this workshop. Direct model-site connectors, in-browser slicing, and CAD come later.
