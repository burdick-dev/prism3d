# Design mandates

These are rules for how the workshop behaves. The colors, type, spacing, radius and logo are in [tokens.md](tokens.md).

## Which designs to use

Start with the [Prism3D design index](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=474-6051) or [launch the walkthroughs](https://www.figma.com/proto/E9YEKj0NUFqlP2XJBoXli2/Prism3D?page-id=474-6050&node-id=474-6051&starting-point-node-id=474-6051&scaling=scale-down). Use Foundations and Components for shared styles and controls. For each workflow, follow the approved interactive frames linked by the issue or these mandates. An interactive example alone does not authorize a feature.

Do not implement from **Prism3D — Design Archive**, reference or superseded pages, or hidden earlier layouts. Proposals and explorations need explicit approval. If an issue links to an old design or the intended frame is unclear, ask which current design to follow.

Rebuilding a screen from [Lit elements](../adr/0008-frontend-composition.md#the-element-contract) without changing what people see or do needs no Figma work. Take changes to navigation, appearance or behavior to the dedicated Figma thread first. See [Working in Figma](figma.md) for how to review, edit and hand off a design.

Foundations and Components are the source of truth for tokens and shared controls ([ADR 0031](../adr/0031-figma-source-of-truth.md)). A change there reaches the code through the export: a thread with Figma access exports the tokens and the component spec, and the same pull request commits the export and makes the code agree. Checks read the committed export, so a design that is ahead of the code fails nothing. [Exporting from Figma](figma-export.md) gives the steps for tokens and the component spec. The stylesheet and [tokens.md](tokens.md) are generated; [Playwright checks the mapped controls](../development/testing.md#component-mappings).

## The screen

Use the [app link rules](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1294-871).
An in-app text destination is a real link styled as an [unselected chip](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=132-1243)
(`link-chip`), even after a visit. This includes article links, section jumps and linked breadcrumbs.
Leave the current crumb plain. Group dense links beside their paragraph and let groups and long
labels wrap. Keep navigation rows, tabs, menus and existing actions intact. **Learn more** and
similar contextual actions look like chips but remain buttons.

Only external text links (`external-link`) are underlined and marked ↗. Use accent, muted after
a visit and ink on hover or focus. Let long addresses break. Give both links and chips a 2 px
accent keyboard focus ring with 2 px clearance.

The workshop keeps navigation in view while pages scroll. The [expanded sidebar and icon rail](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=797-698) show the same primary destinations in the same order and keep the mark at the top. The width button stays at the bottom even in a [short window](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=797-701), where the middle can scroll independently. Rail links and the expand button keep their accessible names and show labels on hover or keyboard focus. Below the divider, the [expanded sidebar](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1201-1402) shows About Prism3D (About Filament in standalone Filament) with the GitHub icon on its right, then Help, then Settings. The About row is 44px high, with a 2px gap before the 40px Help row. To reach Help or Settings from the rail, expand it first. When either is open, the rail shows no selected item. The browser remembers the sidebar width, separately from the profile and fleet layout.

[About Prism3D](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=797-700) is a disclosure in the expanded sidebar, not a dialog. The panel opens above the footer divider and keeps focus on the About button. Tab moves through the links and Close, then to the GitHub icon, Help, Settings, and the width button. Escape within the disclosure or activating Close returns focus to About. Report an issue opens the GitHub issue chooser without workshop details; License opens the repository's AGPL-3.0-or-later license. Show the installed version or build only when known. A [published build](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=807-47665) adds Release notes, linking to its GitHub release or the releases list if the tag is unknown. All About links open in new tabs. There is no update check.

In the expanded sidebar, Help uses the same idle and current styles as Settings. About's label
and icon are muted when closed and use the active text color while the panel is open.
Opening About does not change which page is selected.

On narrow screens, the header stays in view and opens the [Workshop menu](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1201-1666). It lists Settings and then Help after the primary destinations, without About, GitHub or the prototype theme or scenario controls. Guests can open Help but not Settings. Choosing a destination, tapping outside or pressing Escape closes the menu. If dismissal would hide the focused link, focus returns to the menu button.

Every release includes [Help](../adr/0030-help-and-published-docs.md) at `/help`. A bookmark at `/help/{app}/{page}` uses the two parts of a help ID. With no pages installed, show the empty home on [desktop](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1201-1402) and [phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1201-1579), without search, links or an error.

The [Help home](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1203-1542) ([phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1203-1918)) lists General first, then the installed apps that publish pages, in sidebar order. Show each group's name while [loading](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1203-1669) and its page titles as soon as they arrive. If [one index fails](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1203-1793), keep that card in place. **Try again** reloads just that group.

On [desktop](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1170-209), keep search and contents beside the [article](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1170-707). On a [phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1170-1455), the article links back to its group. Neither layout has previous or next links at the end of an article. [Search](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1170-477) covers installed articles only. Help is the same for every profile. A [missing page](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1170-858) offers search and the public docs, not a separate explanation for an absent app. Mark links out of Help with ↗ and an internet requirement.

In the desktop Help contents, each group folds independently. Open the current article's
group by default and start the others closed. Searching keeps the reader's choices and
includes pages in closed groups. The cards on Help home always show their page lists.

In Settings, **Learn more** opens a [Help panel](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1172-1214) beside the cards. It stays on its article across categories until explicitly replaced or closed. Where it cannot fit, use a [sheet](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1172-1652). A setting's **?** opens its [description](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1184-1080); only **Learn more** opens the longer entry, never focus.

The first screen lets a signed-in person connect a printer and watch it. Prism3D tries the connection before saving the printer, so a bad address does not leave an empty card. The screen then shows that printer and the job it is running.

The [Printers fleet view](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=488-158) starts at All printers, in order of Needs attention, Printing, Idle, then Offline, with names breaking ties. A status tile shows the whole-fleet count and filters to that status. Hide offline applies only to All printers. The Printing filter adds sorting by time left or estimated total duration, with unknown times last. Group by Printer model, Brand, or Location to show group headings, then use Only show to narrow to one group.

In the [fleet toolbar](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=488-160), the search hint sits below its field. On wide screens, grouping and sort share the search row so the result count and cards do not move when controls disappear. On [narrow screens](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=488-269), the controls sit below the count. Group by hides when zero or one printer is shown, but an active group restriction can still be cleared. Find a printer matches names or models across the full fleet, including offline printers; clearing it restores the previous view.

The fleet always offers **Cards**, **Compact**, and **Cameras** beside the result count. Cards and Compact use the same chevron after Camera and Options to show or hide details for one printer, including last-known readings on offline printers. In [Cards](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=839-36521) ([phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=839-45693)), collapsing a card shows the same summary as [Compact](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=831-76169), with job progress, warnings, and the available quick actions. The fleet selector still says Cards. The [disclosure](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=839-47584) keeps keyboard focus on the chevron and leaves open camera feeds alone.

Cards remembers which cards were collapsed; Compact separately remembers which tiles were expanded. Search, filters, grouping, sorting, switching layouts, and the fleet's Add/Edit forms preserve those choices for the visit. A fresh visit (opening or reloading Printers) starts with the saved layout, all Cards open and all Compact tiles collapsed. Switching the fleet layout or changing a disclosure does not operate a printer or save a preference.

The [Cameras view](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=843-37226) puts the name, status, progress, file, layer, and light over a 16:9 feed. A chevron collapses one tile to a status row and stops its feed. The card button or red notice pill opens that printer's full card; its chevron returns to the camera. A printer without a camera has a labelled row and can still open its full card. Hiding these rows changes the result count, not the status filters or fleet totals. Collapse, full-card, and play choices last for the visit, even through filters and layout changes. Cameras playback does not turn on lights automatically.

The [floating camera](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=848-38318) is a feed with the same overlays, plus zoom, full screen and Close. It can be moved and resized without leaving the viewport; its position and size reset each time. Floating a second feed returns the previous one to its source. Phone uses Full screen instead of Float, including in Cards and Compact.

The Snapmaker speaks Moonraker: an address, and an API key only when that printer has authorization turned on. The Prusa does not. It speaks PrusaLink on the local network, and Prusa Connect when the cloud account is used. Bambu keeps its own address, serial, and access code. Each protocol arrives with its own connection, and the screen gains that connect form when support for that protocol exists.

The [Bambu setup and control states](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=861-39027) distinguish a reported Developer Mode from a working status connection. If it is off or unverified, offer monitoring-only; only unverified offers a separate confirmation that the person checked LAN Only and Developer Mode on the printer. The check does not operate the printer. Bad credentials or no usable status still stop setup. Edit printer is where a person rechecks or chooses monitoring-only. A connection change or a reliable Off report clears manual confirmation; a reliable On report makes controls verified. Changing to a model with different door-sensor support also requires fresh manual confirmation; editing only the name, location or camera does not.

Show the monitoring or manual state on the card and in Compact, with a way to open Edit printer. Cameras can reach it through the full card. Keep readings and their details visible, disable unavailable printer actions, and do not treat a manually enabled connection as verified or use it for automatic commands. A separately configured Home Assistant outlet has its own controls and confirmation.

Power is shown with the printer. The spool is not filed here. The screen does not embed or query the service telemetry store. A person debugging the process uses that store separately.

The [printer-card icon design](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=488-204) uses a shared bulb in the card and camera and transport icons for Pause and Resume. Icon-only actions have a spoken name and hover/focus help; Stop and plug power keep visible labels and their confirmations. A plug shows watts only when on and the reading is available; a meter without a plug switch is read-only. Wi-Fi retains its dBm reading, and an open-door warning retains its words. Cooling and Heating stay labeled, with a blue snowflake or an orange flame when selected.

The [Bambu fault workflow](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1049-49119) ([phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1049-51437)) offers only the server's actions for the displayed fault. Confirm an action in the card after the physical fix, with hands clear. General controls stay separate. If the result isn't confirmed, **Check printer now** reads status only; the same fault continuing to show is not permission to send again. If the server cannot verify the exact fault and action on that model, follow the guidance at the printer.

Settings opens at `/settings`. The phone and the shell open the same Filament app at `/filament` on this origin. In the full bundle, Production owns the slicer, CAD and the queue. Compose the tools from small elements, not iframe panels. The slicer has one preparation and preview interface, first for server jobs and later for optional browser execution. WebAssembly runs the browser engines, not the pages ([ADR 0008](../adr/0008-frontend-composition.md#one-slicer-interface-two-execution-locations)).

In [Settings](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=451-365), `/settings` opens **General** (sign-in, people, appearance, Home Assistant, and network). **Printers** (`/settings?category=printers`) holds [Default view and Cameras view](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=844-37851) for the signed-in profile. Guests start in Cards and may switch temporarily. Cameras starts with all open tiles live and shows printers without cameras. In **A set number**, the default is two live feeds (including any floating feed), allocated in display order; the rest refresh snapshots every ten seconds by default. **Paused until played** opens a feed only after Play or Float. **Filament** (`/settings?category=filament`) holds Filament API clients and Spoolman access. **Library** (`/settings?category=projects`) holds storage, Discover, and **Project configuration** for [revision policy editing](projects.md#revision-policies). Omit a category with no available sections. Mark browser, workshop, and profile settings where they appear; changing the category neither saves nor discards an open editor. Reload and sign-in returns keep the requested category.

**Maximum frame rate** in the Cameras view card limits each live feed for that profile across Cards, Compact, Cameras and floating playback. Original is the default. Lower limits don't change the snapshot interval or anyone else's feed. Explain that limited RTSP and WebRTC playback uses only key frames.

The [Streaming overlays workflow](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1120-27146) is a workshop-level Admin tool under Printers. Use the same artwork in preview and the OBS source, with transparent graphics when camera video is off. Keep the file name off by default. Confirm the scope and expiry before creating the link, show its URL once, and keep revocation available separately under **Overlay tokens**.

**Storage** (`/settings?category=storage`) is the [installation-wide catalog](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1150-4794)
([phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1150-4963)).
Only Admins can see destinations, check access or edit quotas, warnings and policies.
Keep the [new-content suggestion](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1309-49667)
distinct from the default for new projects. Show unavailable storage separately from low space.
Review a reusable rule without private content. A writer reviews and approves a
whole project in Library ([desktop](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1311-15842)
and [phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1311-19836)).

All Settings categories, including cards contributed by other apps, use the [same card layout](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1294-871).
Each card has one surface, a 1 px line border and `radius/xl` corners. On wide pages, use 20 px
insets and place each card below the shorter of two columns. On narrow pages, use 16 px insets
and stack the cards in reading order. Keep the same reading and keyboard order at either width.

Leave 12 px between groups: title and scope, description, optional **Learn more**, fields with
hints, then wrapping actions. As in [Home Assistant](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=562-6850),
keep setup, checking, errors, the saved summary and editing on the same surface. An embedded
form adds no background, border, shadow or second inset. Keep field outlines, focus and feedback visible.

In General, put [Release updates](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/?node-id=1283-32508)
([phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/?node-id=1283-35794)) after Network.
Leave About and the installed-version line unchanged. Only a local Admin can turn on manual
checks. Show [consent](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/?node-id=1283-32866)
inside the card, with the switch still off. Explain that GitHub sees the server's network
address but receives no workshop data, credentials, installed product, channel or version.
Turning on does not check. Only **Check now**, **Check again** or **Try again** may request
public release metadata. A Member sees a disabled control, never the result. In a Home
Assistant App, defer to Supervisor.

Show a [newer release](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/?node-id=1283-34338)
([phone](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/?node-id=1283-37384)) only for
the installed product and channel. Link its release notes and show backup, migration and
fresh-install requirements. Treat the Workshop as one unit. Do not offer software downloads,
installation or restart actions. Show the last successful check time and mark results stale
after seven days, without refreshing in the background. A failed check is not evidence of
being up to date. Keep Help usable offline. Turning off removes the stored result.

Home Assistant and Discover search use the [saved connection pattern](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=873-13794). Test and save a new connection before storing it. Show status and actions, never a form, for a saved connection. While connected, leave out the address and secret details; keep the provider name. In Edit, use an explicit Replace action to open a blank secret field. Cancel and failed draft tests leave the saved connection unchanged. A confirmed removal returns the card to setup.

Home Assistant shows Connected, Disconnected, or Not connected in words beside the status icon. Disconnected means Prism3D is trying again; Try now makes an immediate check. Not connected means the saved check was refused or failed and the operator should check the settings. Show the address and that the token was saved (never the token itself) only when they help diagnose a failure.

A finished job keeps the events worth remembering, such as started, paused, failed, finished, and filament used. It does not keep a temperature sample for every second. The printer history API gets sampled readings from [Observations](../adr/0013-sampled-readings.md), which keeps them for a limited time.

## Plate check

Follow the [desktop and phone plate checks](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1132-53045) from the shared printer's action menu. Keep calibration and comparison separate. Show the exact photo being saved, number the four corners, and support both dragging and keyboard adjustment. Never take a photo just because someone opened the page.

Distinguish **Possible obstruction**, **No obvious change** and **Unable to compare** in words, not just color. Show changed areas over the current image, with the original and closest reference available for inspection. No result certifies an empty bed. Never couple this view to **Plate cleared**, queue release, start or pause.

Keep automatic checking off by default. In **Calibration**, put the per-printer choice after the empty references and tell the Admin when it can actually run. A staged Production review precedes confirmation; a Bambu preparation report comes **after** the printer accepts a job. Show that preparation advisory beside the job, not as a printer fault. Do not invite anyone to reach into a running machine.

## Timelapses

Follow the [desktop and phone timelapse workflow](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1127-52655) for the printer gallery, viewer, editor, capture settings, file review and background rendering. Recording is a workshop Admin decision, off on each printer until enabled. Show which source produced each recording. Never imply that importing a Bambu recording turns on the printer's timelapse feature. Keep unconfirmed matches separate from playable clips.

Keep playback speed independent of output speed. Save a copy by default. Replacing a recording or deleting it requires confirmation. While rendering, show progress and cancellation both in the render view and in the gallery.

## Starting a print

A person starts a print from a desktop slicer, which sends the job to the printer. Prism3D shows that print and offers the simple controls, such as lights. The screen is not the thing that has to originate the job.

An in-app slicer may also produce a file. It stores that file through Prism3D. The print workflow asks the printer service to upload it and start. The browser does not send the file straight to the printer.

## Filament

The catalog and the spool are different objects. The catalog is the published filament catalog bundled into the image (ADR 0018), built from the Open Filament Database and the sources merged into it: brand, material, color, temperatures, weights, a barcode when one exists, and a store link. The spool is the physical roll: what was paid, where it was bought, where it sits, and what remains.

A spool code opens that spool in the filament app. A location code files the spool in that place. Scanning does not open another site. The phone can read a QR code, and an Android phone can read an NFC tag. An iPhone tag reader is a native client of the same API.

A dryer is a place. Putting a spool there only changes where it sits. Drying is a separate entry: when, how hot, how long, and which spools were inside. A person can type that entry. An AMS writes the same kind of entry for the spools loaded in it, and a finished print reduces what remains. A live sale price is not part of this screen.

## Projects

Follow the approved [Library and Workspace navigation and My Designs flow](projects.md#library-and-workspace) for [#363](https://github.com/prism3d-app/prism3d/issues/363). The older import and detail frames below still describe those operations, not the top-level navigation.

The [Library guide](https://prism3d.app/docs/projects/import/) covers the Discover dialog and Library's manual import form. Both [show the destination](projects.md#multiple-workshop-storage-locations) before saving.

An optional [filesystem Inbox](projects.md#optional-filesystem-inbox) lets either import use a completed 3MF on the server instead of uploading one from the browser.

[Drop a downloaded 3MF](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=632-6303) keeps the selected listing in a dialog over Discover. Sign in, choose a print profile and download on the original site in a separate window or tab. Drop the completed file into Projects or use **Choose file**. Either starts the import, leaves the local copy alone and opens the saved project on success.

The [Library list](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=632-6287) and [project detail](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=632-6297) are different views. The list uses one thumbnail row per project. The detail puts the cover and attribution above Files and the description. Use the 3MF's display details when present, honoring title or attribution the person entered. Use the selected Discover result only to fill gaps. Unknown details stay absent; the page doesn't fetch the source listing, display raw embedded HTML, or modify the saved file.

[Settings → Library → Storage locations](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=451-422) keeps bundled RustFS as the initial default. The workshop can add S3-compatible buckets and server filesystem locations even after the first import. Changing the default affects new projects only. **Move project** transfers an existing project and its revisions explicitly.

## Not on the screen yet

Virtual printers and tag placement are not part of this workshop. Direct model-site connectors, in-browser slicing, and CAD come later.
