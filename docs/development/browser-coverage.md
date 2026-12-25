# Browser coverage by owner

This is the migration ledger for [#560](https://github.com/burdick-dev/prism3d/issues/560).
It identifies **which outcome** an isolated test can replace, and which outcomes still need their original scenario.
A matching title, an HTTP fixture, or a successful build is not evidence for a write to a real service.
The four deployed browser apps have owner suites.

| #560 criterion | Evidence | Limits |
| --- | --- | --- |
| Every app runs alone | Chromium runs the shipped `filament-inventory`, `help-page`, `printers-workshop`, `projects-page`, and `settings-page` through the built manifest and native loader. The other app builds are not served. Printers explicitly opts into a separately built Filament element for its two peer cases. | The fast lanes supply private HTTP fixtures. They don't test owner database writes or deployment admission. |
| Owner and stand-in run the same checks | `contracts.config.ts` runs the same stock/link/native-event, printer identity/disclosure, and Settings contribution assertions on the real and stand-in publications. The opt-in packaged mode binds the stock and printer contracts to the actual owner HTTP and SSE. | Settings contribution cases verify availability and composition with HTTP fixtures. They don't prove provider callbacks, real writes, or stored changes. |
| Per-app CI with consumer fan-out | `tools/ci/browser_apps.py` uses the tested merge diff and manifest `uses`. Selector and `Repository` tests cover owner-only, contract, shared, empty, failure, cancellation and unexpected skip. | [Printers](#real-printers-owner), [Filament](#real-filament-owner) and [Projects](#real-projects-owner) run real SQLite/PostgreSQL pairs separately from the bare app checks and the [small composed suite](../../e2e/composed.md). |
| Bundled scenarios name cross-app outcomes | The ledger maps moved browser cases and remaining release crossings. Real persistence, printed assets and owner-contained media checks run against disposable standalone owners. | Retain package-specific auth, actual inter-owner transitions, shared telemetry and ingress evidence. |
| Testing guide and review rules | [Testing](testing.md#isolated-app-and-bundled-browser-tests) and [local commands](ci.md#temporary-local-only-e2e). | Local-fast and packaged validation are separate. |

## Bare-host contract

The [#550](https://github.com/burdick-dev/prism3d/issues/550) fixture's checks now use shipped publications:

| Behavior | Evidence |
| --- | --- |
| Built manifest, independent assets, import map before scripts, no implicit peer installation | `tools.ci.lit_build` checks the Filament build and then selects Printers without installing Filament, even though Printers declares it. `e2e/projects-bare.browser.ts` checks unknown publications, no API or assets for peers, and placement after a nested history change. |
| Placement is lazy and awaits scoped CSS; two instances share assets; failures recover | `e2e/bare-host.filament.browser.ts` checks the real spool and inventory with browser network failures. Only the open/closed shadow-root rejection substitutes a deliberately invalid module. The owner suite and bare host place the built Filament route without a release shell or Settings. |
| Public inputs, light DOM, loading, missing, unavailable, uninstalled, signed out and stale replies | Filament's `spool.test.ts` checks stock by public `spool-code`, retry, disconnect and remount, invalid data, a retained answer during an outage, access loss and targeted updates. `card.test.ts` in Printers checks bubbling public events and their printer IDs. Shared runtime `reads.test.ts` checks twenty consumers sharing one read and getting one update each. |
| Native stream opened under a prefix refreshes an already shown record | `e2e/contracts/filament.browser.ts` holds a browser `EventSource` response until a real publication shows the first stock value, then opens it without a stock notice. The prefixed private HTTP boundary is fixtured. |
| Forbidden app, host and element imports, invalid templates, manifests, CSS and bundles | `python3 -m tools.ci.lit_build` corrupts only a disposable copy. The cross-app case type-checks the injected re-export of a real Printers type and then requires the named dependency violation. |

## Owner migration ledger

Paths in the first column are bundled specs under `e2e/`, including specs since removed. Paths in the second column
are under `e2e/apps/` unless otherwise noted.

| Bundle | Isolated coverage | Retain until verified at the right boundary |
| --- | --- | --- |
| `bambu-setup.spec.ts` (both cases removed) | `printers/bambu-setup.browser.ts`: phone monitoring mode, no manual action when off, explicit keyboard confirmation when unverified, saved control mode, numeric progress, Pause state and no equipment command. | Both versions use the same private HTTP boundary. |
| `discover-masonry.spec.ts` (removed) | `projects/discover.browser.ts`: 1440/960/390 px mixed heights, 64px thumbnail, exact 16px gap, shortest-column placement, append without moving cards, keyboard order, details and Escape focus. | None. |
| `workshop.spec.ts` | `printers/fleet-layout.browser.ts` replaces one-line clipped printer/file labels and full titles, desktop toolbar and count/sort geometry and phone wrap. The standalone `printers-*.owner.browser.ts` suites preserve persistence for create/edit/remove, actual device commands against the protocol fixture, heater actions and real Observations history, card packing, and producer delivery from a second authenticated tab. | Phone and desktop framing and scroll, one release sign-in, saving appearance in Settings and carrying it across apps, and live Filament placement. |
| `fleet-display.spec.ts` (removed) | `printers/fleet-display.browser.ts`: independent disclosures on phone/desktop, saved default on visit, visit-local toggle, focus, filter persistence and pageshow reset after an externally changed default. `e2e/printers-preferences.owner.browser.ts` preserves the two real screens, scoped write, focus and reload against real persistence instead of intercepted HTTP. | None. |
| `camera-fleet.spec.ts`; `plate-check.spec.ts`; `snapmaker-u1.spec.ts` (removed) | `printers/camera-fleet.browser.ts`: limit, rotation, deterministic age, float/replace/dock, geometry, focus, repacking and phone full screen. `printers/printer-readings.browser.ts`: advisory before layer one, warning only and no overflow, firmware, reported nozzle diameters/missing size, configured mode, focus and no write. `printers-plate-check.owner.browser.ts` preserves actual synthetic USB capture, persisted calibration and reference creation, enable/reload, comparison and reference deletion. | None. |
| `buddy-camera.spec.ts`; `external-camera.spec.ts`; `prusa-fleet.spec.ts`; `prusa-links.spec.ts`; `prusa-snapshot.spec.ts` (all 15 cases moved) | Matching `printers/*.browser.ts`: on-demand/closed Buddy3D socket while offline and no device access, JPEG/MJPEG choice and same-origin relay, private fleet read-only telemetry and edit/remove, priority/retry/opt-out for stills, Prusa source provenance/staleness, explicit sharing, and fallback/recovery. | These already used private HTTP and WebSocket fixtures. |
| `moonraker-camera.spec.ts`; `usb-camera.spec.ts`; `timelapses.spec.ts` | Matching `printers/*.browser.ts`: sparse MJPEG frame/recovery on one socket, Moonraker relay fallback/rotation/preview/selection at both widths, explicit USB choice and missing-device restore, opt-in capture preference and explicit Bambu file review. `printers-timelapses.owner.browser.ts` checks actual layers, inspection, rotation, FFmpeg render, player/media and range bytes. | Retain actual synthetic USB capture and frame rate, Settings-issued overlay grant and revocation in a signed-out browser. |
| `streaming-overlays.spec.ts` | Not moved. | The Settings-to-overlay builder exercises two owners. The signed-out overlay checks the release canvas and lack of a workshop-session request. |
| `saved-connections.spec.ts` (all four moved) | `settings/home-assistant.browser.ts` checks that Edit reveals and focuses the saved URL but not the token field, Replace opens a blank token field, and Cancel saves nothing. It also checks dark phone polling and recovery with exactly `POST { url }` on Try now, and a stale removal conflict that closes the alert dialog and requires a fresh confirmation with the new exact DELETE revision. `e2e/contracts/projects-settings.owner.browser.ts` checks the published Projects contribution: test the saved Brave key with exactly `POST { provider: "brave" }`, hide the field until Replace, focus the blank replacement, Keep and Cancel, and restore focus to Manage without saving. | None. Both old and new cases use private HTTP fixtures, with no Discover page, provider call, or actual persistence. |
| `prusa-accounts.spec.ts` (Settings-only lookup moved) | `e2e/contracts/printers-settings.owner.browser.ts` checks the published Printers account contribution: a 429 and retry use the same exact saved ID and revision, show the organization-scoped printer for review, and restore Manage focus on Escape without reconnecting or enrolling. | Keep the eight phone/desktop cases for the Library contribution's link into General, Host consent return to Settings or Add printer, and saved Host account scope carried into fleet selection, test, and enrollment. |
| `filament.spec.ts` (owner scenarios moved) | `filament/catalog.browser.ts` checks search/PLA, detail Colors, and Back filters, selection and focus; `filament/layout.browser.ts` checks five unequal groups, 11 results, four viewport column counts, no overlap and ≤21px gap. Spool and Places check pending/refused RFID and moves. Real-owner assertions are mapped below. | Installed shell entry, admission and sign-in return, stale Machines slot writes using shared `printer_positions`, and the invoice-to-Settings provider handoff. |
| `filament-api.spec.ts` (client-token case moved) | `filament-clients.owner.browser.ts` preserves anonymous and forged-profile refusal, real registered credentials and scopes, token grant without a Host session, and refusal after revocation. | The Settings client lifecycle remains: the registered client id/secret/address are shown once and the owner's row can be revoked through the Settings contribution. |
| `spoolman.spec.ts` | Not moved. | Proxy/owner peer address and Settings network allowlists. |
| `recent-prints.spec.ts` (moved) | `filament/recent-prints.browser.ts`: the same projected jobs, latest-three cap, date/state, precise grams, no machine name on a phone, and long-name text geometry. | The original browser spec injected every job at the Filament HTTP boundary. Actual Machines history and its reader still have database integration tests; this is a rendering check, not a real cross-app event. |
| `projects.spec.ts` (thumbnail case moved) | `projects/discover.browser.ts`: 64px thumbnail, original link retained on failure, copy status and exact clipboard URL, SearXNG attribution after staging a different provider. `projects/navigation.browser.ts` separately covers bookmark/Back/focus and the no-provider Settings destination. | Real Host redirects and no-JS fallback, forged header rejection, sign-in and Settings navigation. |
| `projects-grouped-import.spec.ts`; `projects-local.spec.ts` (moved to standalone Projects) | Projects intake, receipt and library suites check browser review; `projects-grouped-import.owner.browser.ts` and `projects-local.owner.browser.ts` also check real saved credits, exact originals, independent copies, Inbox and stored privacy/legacy snapshot behavior. | None; the standalone fixture includes the real Projects service and managed local Storage on both engines. |
| `projects-import.spec.ts` (split into standalone Projects) | `projects/discover.browser.ts` checks private link text and native dialog/chooser. `projects-import.owner.browser.ts` and `projects-storage.owner.browser.ts` keep real 3MF rebuild/original bytes, MakerWorld and Inbox, scoped retries, saved credit, branching, snapshot/restore, exact downloads, revision preview and working directory. The external-edit case still moves a project to a real sandbox filesystem, simulates an edit in its checked tmpfs mount, and observes the stored capture. | No storage or external-edit assertions were replaced with fixtures. |
| `my-designs.spec.ts`; `projects-print-uploads.spec.ts` (moved to standalone Projects) | Workspace/Uploads isolated tests check exact revision, Back focus, access refusal and phone recovery. `projects-my-designs.owner.browser.ts` and `projects-print-uploads.owner.browser.ts` also keep the stored item/revision/snapshot lifecycle and actual retained uploaded bytes, discard, recovery and pin. | The separate profile-switch case in `passkeys.spec.ts` still crosses Host identity and My Designs. |
| `default-search-provider.spec.ts`; `searxng-engines.spec.ts`; `community-accounts.spec.ts` | Not moved. | Settings writes visible to Discover, saved engines affecting provider results, and same-tab account authorization and disconnect. |
| `settings.spec.ts`; theme control portion of `workshop.spec.ts` (split) | `settings/settings.browser.ts`: General without contributors, role-scoped sign-in controls, rejected write/retry/reload, keyboard theme selection, scheme/foreground/background, reload retention and phone system fallback. It also keeps the AI provider removal dialog open during the one fixtured DELETE (Escape and outside click) and checks the empty provider list after removal. `e2e/printers-preferences.owner.browser.ts` preserves the Admin recording threshold save, reload and restoration. | Keep installed-owner card packing and keyboard navigation, Host sign-in return, Back/Forward and focus between General and the real Projects storage contribution, Projects failure isolation with shell links intact, and Home Assistant dryer binding across Host and Filament. Keep the saved canvas surviving real app navigation and loading before modules. |

The saved Brave-key and Prusa lookup cases run only on the owner side of the existing Settings contribution
fixture. The shared contract cases still run against both owner and stand-in publications; the stand-ins do not
implement the real owners' credential workflows.

### Real Printers owner

[#771](https://github.com/burdick-dev/prism3d/issues/771) uses the existing
[owner configuration](../../e2e/owner.config.ts), not the bare-host HTTP fixtures. From the repository root:

```sh
bun install --frozen-lockfile
bun run --cwd apps/printers/web build
bun run --cwd apps/settings/web build
bun run --filter @prism3d/host build:printers-only
export PRISM3D_E2E_PRINTERS_DIST="$PWD/host/web/dist-release/printers-only"
python3 -m tools.e2e.sandbox printers --engine sqlite
python3 -m tools.e2e.sandbox printers --engine postgres
```

Both commands run the same files in Chromium. Each gets its own ports, schema job, databases, keys and
Compose project. The Workshop process registers Host (identity and shell) and Machines (Printers), with
the Settings publication and Caddy proxy. Only the sandbox issuer, simulated Moonraker and moving USB
test pattern supply external input. No Filament, Projects, Production, search, Home Assistant or physical
camera is needed. This is a reduced test configuration, not a new distribution.

SQLite (also the default) uses two files and no PostgreSQL service or connection URL. The
[PostgreSQL overlay](../../e2e/printers-postgres.yaml) supplies just the two private owner databases.
[Setup](../../e2e/owner-session.config.ts) matches the signed-in Admin's profile and the recording
policy's fresh revision to native rows in the requested engine. The [reader](../../e2e/owner-database.ts)
uses `psql` in the disposable database containers or a one-shot, network-disabled Bun reader with
the SQLite volume mounted read-only. It never tries the other backend. No database or session is reused.

| Behavior | Real browser proof |
| --- | --- |
| Connection and status | [Printer setup](../../e2e/printers-owner.browser.ts): rejected key saves nothing, correction connects, the running job returns after reload. Retain the U1 readings, phone labels, edit with saved key, canceled removal and confirmed removal. |
| Control authorization | [Controls](../../e2e/printers-controls.owner.browser.ts): a separate Guest can monitor but has no Pause control; a direct pause is refused (401) and the simulated printer stays printing. The Admin pauses that same job, resumes, changes the light, dismisses then confirms Stop and clears the plate. The heater panel keeps real sampled history and temperature refusal. |
| Fleet delivery and layout | [Fleet](../../e2e/printers-fleet.owner.browser.ts): responsive packing and a second authenticated tab's printer arrives by SSE without a list refresh. |
| Saved view and recording threshold | [Preferences](../../e2e/printers-preferences.owner.browser.ts): check real profile-scoped save, chooser focus, details through Add/Cancel, a visit-only toggle and reset on reload. Workshop recording policy survives a stale revision conflict and reload; a current revision restores the default. |
| Saved camera references | [Plate check](../../e2e/printers-plate-check.owner.browser.ts): require inspection, calibrate, enable and reload, compare on desktop and phone, then remove and verify reset after reload. |
| Physical print and media | [Timelapses](../../e2e/printers-timelapses.owner.browser.ts): a captured layer alone does not qualify. Positive simulated flow records the job. Verify the [physical history view](README.md#print-history-recording-policy) and its link to the original clip, range bytes, decoded rotated video after reload and a separate rendered copy without another print. There is no physical-history HTTP list; the heater graph and gallery alone cannot prove it. |

This checks browser reload, not a process restart. Keep actual Filament spool updates, release navigation,
multi-owner Settings composition, shared admission and overlay revocation in the bundled suite.

### Real Filament owner

[#772](https://github.com/burdick-dev/prism3d/issues/772) runs the same
[owner suite](../../e2e/owner.config.ts) twice. From the repository root:

```sh
bun install --frozen-lockfile
bun install --cwd e2e --frozen-lockfile
sh e2e/run-standalone.sh --engine sqlite --config owner.config.ts
sh e2e/run-standalone.sh --engine postgres --config owner.config.ts
```

Each run starts [standalone Filament](../../compose.filament.yaml) with its own Caddy proxy, Host
identity and shell, Settings publication and [private protocol fixture](../../e2e/standalone.yaml).
No other app service or live equipment is needed. [Setup](../../e2e/owner-session.config.ts) creates
an Admin with a virtual passkey, requires sign-in and matches the profile to the fresh Host database.
The catalog purchase test matches the new spool code, lot, seller and unassigned place to a native
`spools` row. The [read-only checks](../../e2e/owner-database.ts) use `host.sqlite3` and
`filament.sqlite3` or the [two private PostgreSQL databases](../../deploy/compose/filament.postgres.yaml),
never a fallback. The published catalog is SQLite on **both** engines and cannot prove inventory storage.

The [inventory cases](../../e2e/filament-owner.browser.ts) and [API client case](../../e2e/filament-clients.owner.browser.ts)
retain the single-owner assertions from `filament.spec.ts` and `filament-api.spec.ts`. Both create real stock
through the [catalog purchase form](../../e2e/filament-inventory.ts).

| Workflow | Evidence in standalone Filament |
| --- | --- |
| Published catalog and catalog purchase | Real counts and attribution, search/detail identity and colors, unknown record refusal, saved lot and the spool visible in Holding, stock search and the color's inventory. The release sidebar link still runs in the bundle. |
| Printed spool, color and place labels | Actual PNG previews and PDF responses; the browser saves both spool formats under the exact names. The saved PNG matches the served bytes; both the served and saved PDFs are checked for binary framing and the 40 × 30 mm page. Independent PDF renders can number internal resources differently. The short link opens the spool, and the shelf's code link focuses its print action. QR raster decoding remains in the Filament service integration suite. |
| Stock lifecycle and moves | Weigh, mark used up, remove, restore and check the new weight after reload. Move a new spool from Holding to a shelf, dryer and Holding. Total stock increases by one; the dryer count rises only while the spool is there. Reload and return it to its saved home; check the shelf link. Pending move dismissal remains in `apps/filament/places.browser.ts`. |
| NFC and manual drying | A duplicate tag (409) leaves the second spool untagged. Remove it from the first, retry on the second and verify it after reload. A drying record defaults to the spool's dryer, and the corrected run survives reload and appears in the dryer's last-dried record. |
| Live stock after reload | Reload My spools, connect to the real Filament event stream, then import in a second tab. Check the new link and incremented stock count without refreshing. Reload again and verify the link, count and service totals. |
| Invoice review and receiving | The browser uploads the fixture email to the real parser and opens its four-line review without changing stock counts. Receiving one of two persisted on-order spools leaves only the other on order; the real Places response includes the received spool and Holding links to it. Exact upload bytes are also checked in the isolated invoice suite. |
| Sessionless scale | Anonymous and forged profiles cannot list clients. An Admin registers a scale. Its `spools:read` token can read stock but cannot weigh it (403, still 840 g). Retry with `condition:write` and verify 635 g after reload. Revocation rejects both the issued token and a new grant (401). |

This tests browser reload, not process restart. The separate [standalone sign-in flow](../../e2e/standalone-login.ts)
covers Guest and Member policy changes. Keep Workshop admission and bookmarks, Settings handoffs, gateway
address checks, Machines slot conflicts and real printer stock synchronization in
[combined E2E](https://github.com/burdick-dev/prism3d/issues/536).

### Real Projects owner

Run [#773](https://github.com/burdick-dev/prism3d/issues/773) from the repository root. Both commands
select the same [owner tests](../../e2e/owner.config.ts) in Chromium, each in a fresh sandbox:

```sh
bun install --frozen-lockfile
bun install --cwd e2e --frozen-lockfile
sh e2e/run-projects-standalone.sh --engine sqlite --config owner.config.ts
sh e2e/run-projects-standalone.sh --engine postgres --config owner.config.ts
```

The [sandbox](../../e2e/projects-standalone.yaml) runs Projects with managed local Storage, a trusted
identity Host, the Settings publication and Caddy. It supplies a read-only Inbox and a disposable test
drive. Discover listings and search results are fixtures; no live provider, Printers, Filament or
Production service is needed. Bare-host HTTP fixtures cannot prove authorization or persistence.

The [native reader](../../e2e/owner-database.ts) checks three stores independently. It reads only
the requested engine: SQLite files mounted read-only or [private PostgreSQL servers](../../e2e/projects-postgres.yaml)
started by the sandbox. [Setup](../../e2e/owner-session.config.ts) checks the new Admin in Host. The access test
matches the fresh project, file, revision and parent IDs against Projects history. The storage test
matches the newly registered drive's ID and name against the Storage catalog.

| Behavior | Real browser proof |
| --- | --- |
| Membership and revision retry | [Access](../../e2e/projects-access.owner.browser.ts): a Member imports a private 3MF. The workshop Admin sees no project and gets 404 for both the original and an edit. The same edit succeeds for the Member; replay returns the same file and revision IDs. Both download links return their exact, distinct archives after reload. |
| Import and recovery | [Import](../../e2e/projects-import.owner.browser.ts): correct a rejected Inbox title without losing the selection. Recover a lost save or receipt without duplicating the project. Check the rebuilt 3MF parts separately from the original ZIP bytes. |
| Grouped and local files | [Grouped intake](../../e2e/projects-grouped-import.owner.browser.ts) keeps same-name ZIP members, credit and bytes separate, recovers a committed receipt and copies an earlier revision. [Local intake](../../e2e/projects-local.owner.browser.ts) checks STEP and Inbox originals, source IDs and private evidence exclusion. |
| History and storage | [Import](../../e2e/projects-import.owner.browser.ts) checks branch parents, exact downloads, recorded inputs, previews and snapshot export/restore. [Storage](../../e2e/projects-storage.owner.browser.ts) changes the default, moves the same project, downloads it after reload and captures manual and automatic external edits. |
| Saved references | [My Designs](../../e2e/projects-my-designs.owner.browser.ts) reopens the selected revision by ID after a later save and reload, checks focus and Back, and reopens model and snapshot selections. Its simulated loss of access checks stale details, not server authorization. |
| Private print uploads | [Uploads](../../e2e/projects-print-uploads.owner.browser.ts) discards a sliced upload, reloads on a phone, recovers it and checks the pinned state and retention reason. |

This proves browser reload, not process restart. Keep bundled sign-in, profile switching, Settings
navigation and real cross-app file handoffs in the [release suite](#crossings-that-need-a-release).

## Crossings that need a release

| Behavior | Existing release evidence to preserve |
| --- | --- |
| A deployment lists exactly the installed apps; omitted apps are not contacted. | The [composed suite](../../e2e/composed.md) runs the full Workshop and both `reduced-release.ts` profiles on each engine. Keep `navigation.spec.ts` and `workshop-without-filament.ts` for wider release coverage. |
| Navigation across apps preserves access and framing on desktop and phone. | `navigation.spec.ts` and the navigation part of `workshop.spec.ts`: destinations, selected location, focus, collapse/expand, keyboard and scroll. |
| One Host session opens all admitted apps; one grant change takes effect everywhere. | `passkeys.spec.ts`, `people.spec.ts`, real admission cases in `projects.spec.ts` and `filament.spec.ts`, and the single-runtime and admission assertions in `release-routing.spec.ts`. |
| Printers displays and follows a real Filament spool. | `composed.browser.ts` follows the live weight change and reopens the same placement and spool after a Workshop restart. `workshop.spec.ts` also covers a failed publication and reload recovery. `printers/filament-placement.browser.ts` proves the consumer with a stand-in but cannot replace this crossing. |
| An owner contributes its settings and does not break other installed owners when down. | `settings.spec.ts`, `reduced-release.ts`, and `release-routing.spec.ts`; retain the user-facing distinctions between service unavailable and not installed. |

The remaining bundled specs use these boundaries:

| Spec | Boundary that needs the release |
| --- | --- |
| `community-accounts.spec.ts`, `default-search-provider.spec.ts`, `searxng-engines.spec.ts` | Settings credential consent/revocation or saved provider/engine preferences applied by Projects and Discover. |
| `filament-api.spec.ts`, `spoolman.spec.ts` | Settings-to-Filament client lifecycle, Workshop gateway issuance and refusal after revocation without a Workshop session, trusted caller address provenance, and Host network policy. Detailed client-token semantics are tested in standalone Filament. |
| `filament.spec.ts` | Host admission and bookmarks, real Machines/Filament refusal of stale and missing slot reviews without saving a spool or tag, and the missing AI provider link into Settings. The linking case keeps the dialog open while the real write is pending. |
| `prusa-accounts.spec.ts` | Library-to-General account link, Host consent return to two destinations, and the fleet's use of the Host account and printer enrollment contracts. |
| `navigation.spec.ts`, `workshop.spec.ts` | Release shell, installed links, app navigation, preference propagation and the actual Filament spool publication on a printer. |
| `passkeys.spec.ts`, `people.spec.ts`, `projects.spec.ts`, `release-routing.spec.ts` | Host identity and session revocation, admission and exact return destinations, invite/setup/device transitions, and shared Lit release assets. |
| `settings.spec.ts` | Host admission/return and Home Assistant source changes against a real Filament dryer; release Settings composition and history across installed contributions; Projects service outage without losing General or the shell's Library/Workspace routes. |
| `streaming-overlays.spec.ts`, `usb-camera.spec.ts` | Settings configures the Printers overlay; a signed-out browser sees only the token-scoped projection and loses the actual relay on revocation. The release also provides the transparent canvas before modules are loaded. |

In-process Machines material/placement and Host AI contracts are not private browser HTTP projections. Filament's
slot cases that read real `printer_positions` still need the Machines/Filament bundle; the isolated route's API
fixture does not verify that owner crossing. The owner suites use the same official random-port runner as
packaged E2E, but install only a single owner plus platform dependencies. In standalone Projects, this includes
the disposable trusted Host and private local Storage, not Printers or Filament.
