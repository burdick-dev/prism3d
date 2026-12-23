# Browser coverage by owner

This is the migration ledger for [#560](https://github.com/burdick-dev/prism3d/issues/560).
It identifies **which outcome** an isolated test can replace, and which outcomes still need their original scenario.
A matching title, an HTTP fixture, or a successful build is not evidence for a write to a real service.

| #560 criterion | Checkpoint evidence | What remains |
| --- | --- | --- |
| Every app runs alone | Real route-level pilots for Filament, Printers, Projects and Settings; the first three never load Settings. | Replace the temporary legacy route mounts with the released publications after [#554](https://github.com/burdick-dev/prism3d/issues/554), [#555](https://github.com/burdick-dev/prism3d/issues/555) and [#556](https://github.com/burdick-dev/prism3d/issues/556). Exercise all applicable scenarios there. Do not treat a production screen with fixture data as a released standalone app. |
| Owner and stand-in run the same checks | `contracts.config.ts` runs the same `filament.browser.ts` and `printers.browser.ts` against both builds. An opt-in disposable owner API run checks actual reads and that a committed spool update sends a native event. | Rerun the two negative controls and the disposable owner mode on the candidate. Add conformance for newly published crossings used by the migrated routes; do not rename private HTTP fixtures into published contracts. |
| Per-app CI with consumer fan-out | `tools/ci/browser_apps.py` uses the tested merge diff and manifest `uses`. Selector and `Repository` tests cover owner-only, contract, shared, empty, failure, cancellation and unexpected skip. | Prove the actual matrix on the published head and record hosted timings. The packaged E2E job and cache stay paused under [#573](https://github.com/burdick-dev/prism3d/issues/573). |
| Bundled scenarios name cross-app outcomes | Installed app list, navigation, shared admission, published spool placement, and the retained crossings below. | No bundled scenarios were removed at this checkpoint. Move the owner-only assertions and narrow the bundled suite only after equivalent coverage is verified. |
| Testing guide and review rules | [Testing](testing.md#isolated-app-and-bundled-browser-tests) and [local commands](ci.md#temporary-local-only-e2e). | Keep these in sync with the actual release mounts and hosted jobs before review. |

## Owner migration ledger

Paths in the first column are existing bundled specs under `e2e/`. Paths in the second column are under `e2e/apps/`.

| Bundle | Isolated coverage | Retain until verified at the right boundary |
| --- | --- | --- |
| `bambu-setup.spec.ts` | `printers/bambu-setup.browser.ts`: phone monitoring mode, no manual action when off, explicit keyboard confirmation when unverified, saved control mode, no equipment command. | The old setup scenario is HTTP-fixtured too; remove it once the released isolated route passes the same outcomes. |
| `discover-masonry.spec.ts` | `projects/discover.browser.ts`: mixed heights, exact gap, append without moving cards, intermediate/phone reflow, keyboard order, details and Escape focus. | Remove the old layout scenario only after checking those assertions in the released isolated route. |
| `workshop.spec.ts` | Printers action, controls, toolbar, heater and event suites: add/refusal, edit/remove, confirmation and disabled states, placement, temperature UI, counts and width, named EventSource notices. | Service persistence, real device commands, Observations graph, and publishing an event from a different authenticated tab. Keep the layout assertions specific to the shell. |
| `fleet-display.spec.ts` | `printers/fleet-display.browser.ts`: independent disclosures on phone/desktop, saved default on visit, visit-local toggle, focus, filter persistence and pageshow reset. | Settings-to-Printers preference update through actual profile-scoped storage. |
| `camera-fleet.spec.ts`; `plate-check.spec.ts`; `snapmaker-u1.spec.ts` | Printers camera layouts/rotation/limits/phone full screen, advisory before layer one, firmware/nozzle/mode presentation. | Snapshot-age state, real reference capture/comparison, and equipment protocol outcomes. |
| `buddy-camera.spec.ts`; `external-camera.spec.ts`; `moonraker-camera.spec.ts`; `prusa-fleet.spec.ts`; `prusa-links.spec.ts`; `prusa-snapshot.spec.ts`; `usb-camera.spec.ts`; `timelapses.spec.ts`; `streaming-overlays.spec.ts` | Not moved. | These are Printers behaviors; retain the real synthetic relay, provider, capture, FFmpeg, and auth/grant outcomes until portable owner fixtures can prove them. |
| `prusa-accounts.spec.ts`; `saved-connections.spec.ts` | Not moved. | Settings UI, scope and consent, equipment lookup/retry and navigation/return boundaries. Some owner-only portions still need separation. |
| `filament.spec.ts` | Filament catalog, spool, places, layout, invoice and receiving suites: filters and Back, holding/add/search, short-code and label controls, typed weight, place-code focus, pending and refused RFID/move, masonry, invoice review, receiving into Holding. | Packaged catalog contents/attribution, actual PDF/PNG and QR bytes, used-up/restore and move lifecycle, duplicate NFC, drying and history, authenticated proxy admission, two-tab event production, real invoice parser/no-write behavior, Settings landing. |
| `filament-api.spec.ts`; `spoolman.spec.ts`; `recent-prints.spec.ts` | Not moved. | Client admission/token/revocation, proxy address and real persisted network allowlists, and Machines history shown from Filament after printer removal. |
| `projects.spec.ts` | `projects/navigation.browser.ts`, `projects/discover.browser.ts`: bookmark restoration/Back/focus, thumbnail failure, original link and clipboard, no-provider setup link. | Actual Host redirects and no-JS fallback, header rejection, sign-in and Settings navigation, provider attribution. |
| `projects-grouped-import.spec.ts`; `projects-local.spec.ts` | Projects intake, receipt and library suites: phone review, ZIP member credits, single file, lost-response retry without resending, exact STEP original revision link. | Actual saved credits/bytes, independent copies, Inbox, privacy/legacy snapshot and persistence. |
| `projects-import.spec.ts` | `projects/discover.browser.ts`: private link text without visiting the source; native dialog, Escape, chooser and review. | Do not remove real 3MF rebuild and originals, MakerWorld and Inbox, retries, saved credit, branching, snapshot/restore, working directory, trace/preview and explicit filesystem move. |
| `my-designs.spec.ts`; `projects-print-uploads.spec.ts` | Projects workspace and uploads suites: exact older revision, Back focus, later access refusal/privacy, phone discard/reopen/recover/pin. | Actual create/revise and snapshot/model lifecycle, and real retained upload bytes/expiry/protection. |
| `default-search-provider.spec.ts`; `searxng-engines.spec.ts`; `community-accounts.spec.ts` | Not moved. | Settings writes visible to Discover, saved engines affecting provider results, and same-tab account authorization and disconnect. |
| `settings.spec.ts`; theme control portion of `workshop.spec.ts` | `settings/settings.browser.ts`: General without contributors, role-scoped controls, keyboard theme selection, saved theme and system fallback. | Owner contributions, Settings links/return and failure isolation, and the saved canvas surviving real app navigation and loading before modules. |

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
