# Browser coverage by owner

This is the migration ledger for [#560](https://github.com/burdick-dev/prism3d/issues/560).
It identifies **which outcome** an isolated test can replace, and which outcomes still need their original scenario.
A matching title, an HTTP fixture, or a successful build is not evidence for a write to a real service.

| #560 criterion | Evidence | Limits |
| --- | --- | --- |
| Every app runs alone | Chromium runs the shipped `filament-inventory`, `printers-workshop`, `projects-page`, and `settings-page` through the built manifest and native loader. The other app builds are not served. Printers explicitly opts into a separately built Filament element for its two peer cases. | The fast lanes supply private HTTP fixtures. They don't test owner database writes or deployment admission. |
| Owner and stand-in run the same checks | `contracts.config.ts` runs the same stock/link/native-event, printer identity/disclosure, and Settings contribution assertions on the real and stand-in publications. The opt-in packaged mode binds the stock and printer contracts to the actual owner HTTP and SSE. | Settings contribution cases verify availability and composition with HTTP fixtures. They don't prove provider callbacks, real writes, or stored changes. |
| Per-app CI with consumer fan-out | `tools/ci/browser_apps.py` uses the tested merge diff and manifest `uses`. Selector and `Repository` tests cover owner-only, contract, shared, empty, failure, cancellation and unexpected skip. | Prove the matrix on the published head and record hosted timings. The packaged E2E job and cache stay paused under [#573](https://github.com/burdick-dev/prism3d/issues/573). |
| Bundled scenarios name cross-app outcomes | The ledger maps removed browser-only cases and lists remaining release crossings. | Remaining package-only checks include owner persistence, printed assets and physical-protocol simulations. They are not evidence that every bundled test is cross-app; keep them until a separate owner fixture can test the same outcomes. |
| Testing guide and review rules | [Testing](testing.md#isolated-app-and-bundled-browser-tests) and [local commands](ci.md#temporary-local-only-e2e). | Local-fast and packaged validation are separate. |

## Owner migration ledger

Paths in the first column are existing bundled specs under `e2e/`. Paths in the second column are under `e2e/apps/`.

| Bundle | Isolated coverage | Retain until verified at the right boundary |
| --- | --- | --- |
| `bambu-setup.spec.ts` (both cases removed) | `printers/bambu-setup.browser.ts`: phone monitoring mode, no manual action when off, explicit keyboard confirmation when unverified, saved control mode, numeric progress, Pause state and no equipment command. | Both versions use the same private HTTP boundary. |
| `discover-masonry.spec.ts` (removed) | `projects/discover.browser.ts`: 1440/960/390 px mixed heights, 64px thumbnail, exact 16px gap, shortest-column placement, append without moving cards, keyboard order, details and Escape focus. | None. |
| `workshop.spec.ts` | `printers/fleet-layout.browser.ts` replaces one-line clipped printer/file labels and full titles, desktop toolbar and count/sort geometry and phone wrap. Printer actions, controls, heater and event suites separately test refusal, drafts, confirmation, placement, readings and named EventSource notices. | Phone and desktop framing, service persistence, actual printer commands, Observations graph, and event publication from a different authenticated tab. |
| `fleet-display.spec.ts` (four disclosure cases and pageshow moved) | `printers/fleet-display.browser.ts`: independent disclosures on phone/desktop, saved default on visit, visit-local toggle, focus, filter persistence and pageshow reset after an externally changed default. | Settings-to-Printers preference save through two real screens and navigation; the HTTP persistence is fixtured. |
| `camera-fleet.spec.ts`; `plate-check.spec.ts` (advisories moved); `snapmaker-u1.spec.ts` | `printers/camera-fleet.browser.ts`: limit, rotation, deterministic age, float/replace/dock, geometry, focus, repacking and phone full screen. `printers/printer-readings.browser.ts`: advisory before layer one, warning only and no overflow, firmware, reported nozzle diameters/missing size, configured mode, focus and no write. | The USB capture/comparison and saved reference lifecycles remain in `plate-check.spec.ts`. |
| `buddy-camera.spec.ts`; `external-camera.spec.ts`; `prusa-fleet.spec.ts`; `prusa-links.spec.ts`; `prusa-snapshot.spec.ts` (all 15 cases moved) | Matching `printers/*.browser.ts`: on-demand/closed Buddy3D socket while offline and no device access, JPEG/MJPEG choice and same-origin relay, private fleet read-only telemetry and edit/remove, priority/retry/opt-out for stills, Prusa source provenance/staleness, explicit sharing, and fallback/recovery. | These already used private HTTP and WebSocket fixtures. |
| `moonraker-camera.spec.ts`; `usb-camera.spec.ts`; `timelapses.spec.ts`; `streaming-overlays.spec.ts` | Not moved. | Retain synthetic relay, capture, FFmpeg, signed-out playback and auth/grant outcomes; the Settings-to-overlay builder exercises two owners. |
| `prusa-accounts.spec.ts`; `saved-connections.spec.ts` | Not moved. | Settings UI, scope and consent, equipment lookup/retry and navigation/return boundaries. Some owner-only portions still need separation. |
| `filament.spec.ts` (catalog UI and geometry moved) | `filament/catalog.browser.ts` checks catalog search/PLA, detail Colors, and Back filters, selection and focus; `filament/layout.browser.ts` checks five unequal groups, 11 results, four viewport column counts, no overlap and ≤21px gap. Spool/places/invoice/receiving tests also cover typed weight, holding, label focus/destinations, pending/refused RFID and moves, exact invoice input, and receiving. | Shell entry and real catalog counts/attribution, actual PDF/PNG and QR bytes, used-up/restore and move lifecycle, duplicate NFC, drying and history, authenticated proxy admission, two-tab event production, real invoice parser/no-write behavior and Settings landing. |
| `filament-api.spec.ts`; `spoolman.spec.ts`; `recent-prints.spec.ts` | Not moved. | Client admission/token/revocation, proxy address and real persisted network allowlists, and Machines history shown from Filament after printer removal. |
| `projects.spec.ts` (thumbnail case moved) | `projects/discover.browser.ts`: 64px thumbnail, original link retained on failure, copy status and exact clipboard URL, SearXNG attribution after staging a different provider. `projects/navigation.browser.ts` separately covers bookmark/Back/focus and the no-provider Settings destination. | Real Host redirects and no-JS fallback, forged header rejection, sign-in and Settings navigation. |
| `projects-grouped-import.spec.ts`; `projects-local.spec.ts` | Projects intake, receipt and library suites: phone review, ZIP member credits, single file, lost-response retry without resending, exact STEP original revision link. | Actual saved credits/bytes, independent copies, Inbox, privacy/legacy snapshot and persistence. |
| `projects-import.spec.ts` | `projects/discover.browser.ts`: private link text without visiting the source; native dialog, Escape, chooser and review. | Do not remove real 3MF rebuild and originals, MakerWorld and Inbox, retries, saved credit, branching, snapshot/restore, working directory, trace/preview and explicit filesystem move. |
| `my-designs.spec.ts`; `projects-print-uploads.spec.ts` | Projects workspace and uploads suites: exact older revision, Back focus, later access refusal/privacy, phone discard/reopen/recover/pin. | Actual create/revise and snapshot/model lifecycle, and real retained upload bytes/expiry/protection. |
| `default-search-provider.spec.ts`; `searxng-engines.spec.ts`; `community-accounts.spec.ts` | Not moved. | Settings writes visible to Discover, saved engines affecting provider results, and same-tab account authorization and disconnect. |
| `settings.spec.ts`; theme control portion of `workshop.spec.ts` (split) | `settings/settings.browser.ts`: General without contributors, role-scoped sign-in controls, rejected write/retry/reload, keyboard theme selection, scheme/foreground/background, reload retention and phone system fallback. | Owner contributions, Settings links/return and failure isolation, and the saved canvas surviving real app navigation and loading before modules. |

## Crossings that need a release

| Behavior | Existing release evidence to preserve |
| --- | --- |
| A deployment lists exactly the installed apps; omitted apps are not contacted. | `navigation.spec.ts` in the full bundle and `reduced-release.ts` and `workshop-without-filament.ts` in the reduced builds. |
| Navigation across apps preserves access and framing on desktop and phone. | `navigation.spec.ts` and the navigation part of `workshop.spec.ts`: destinations, selected location, focus, collapse/expand, keyboard and scroll. |
| One Host session opens all admitted apps; one grant change takes effect everywhere. | `passkeys.spec.ts`, `people.spec.ts`, real admission cases in `projects.spec.ts` and `filament.spec.ts`, and the single-runtime and admission assertions in `release-routing.spec.ts`. |
| Printers displays and follows a real Filament spool. | The spool cases in `workshop.spec.ts`: native update after a real Filament write, link to the corresponding spool, local failed publication, reload recovery. `printers/filament-placement.browser.ts` proves the consumer with a stand-in but cannot replace this crossing. |
| An owner contributes its settings and does not break other installed owners when down. | `settings.spec.ts`, `reduced-release.ts`, and `release-routing.spec.ts`; retain the user-facing distinctions between service unavailable and not installed. |

In-process Machines material/placement and Host AI contracts are not the private browser HTTP projections.
For Filament behavior that needs real persistence, seed a disposable standalone Filament service and forward only
its owner requests and SSE. For Projects, use the real Projects service behind a narrowly scoped disposable
trusted Host as in `e2e/projects-standalone.yaml`. For device-backed Printers behavior, use the landed Printer
service with injected identity, configuration and equipment fixtures. These seams keep the real screen and owner
implementation without requiring other app UIs or live equipment.
