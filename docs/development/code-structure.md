# Code structure

These are the rules reviewers apply to how code is laid out. Linters and CI enforce the limits that can be measured. The rest is judged in review, before style comments, against the reasons below.

## Limits

CI fails when a limit is passed. Do not raise a limit to fit a change. Split the code instead.

| What | Limit | Enforced by |
| --- | --- | --- |
| Rust function | 80 lines, cognitive complexity 20, nesting depth 4, 6 arguments | Clippy, through `clippy.toml` and `[workspace.lints]` |
| Rust source file | 400 lines | The [ratchet](ci.md#ratchet) |
| Web function or component | 80 lines, cognitive complexity 15 | Biome, through `biome.json` |
| Web TypeScript file | 250 lines | The [ratchet](ci.md#ratchet) |
| Web CSS file | 300 lines | The [ratchet](ci.md#ratchet) |

Files already over a limit are listed in `tools/ci/ratchet.txt` and may only shrink. Tests are exempt from the file limit, but not from the function limit.

An exemption is written where it applies, with its reason and the change that removes it. Examples are a `biome-ignore` with a reason, or an `overrides` entry in `biome.json`. An exemption with no reason is rejected in review.

## Repository layout

Prism3D is one repository, and its folders mirror the app map ([ADR 0003](../adr/0003-compile-time-crates.md#one-repository-laid-out-by-app), [ADR 0010](../adr/0010-running-services.md)):

```
apps/
  printers/     service/   web/
  filament/     service/   web/
  projects/     service/   web/
  production/   service/   web/
  automations/             web/
  settings/                web/
host/           service/   web/      sign-in, configuration, the shell
observations/   service/             workshop time series
storage/        service/             managed files and objects
shared/                              code more than one app uses
```

- An app's server code and web code sit together under its folder. Settings has screens only.
- `host/` contains the common host and the release entry points. Only the entry points link the selected backend implementations and register them together ([ADR 0003](../adr/0003-compile-time-crates.md)). Keep domain logic out of that wiring.
- `observations/service/` owns the installation's [measurement history](../adr/0013-sampled-readings.md) and its migrations. Apps use the contract in `shared/contracts`, not a copy of the storage code.
- `storage/service/` owns [managed storage](../adr/0029-managed-storage.md). Extract the reusable adapters and registry, not Projects' revision, membership or retention rules.
- `shared/` holds what more than one app uses: the web runtime, design tokens, contract definitions and their stand-ins, the filament rules library, and test helpers.
- Nothing under one app's folder is imported by another app. Code two apps need moves to `shared/`, or is reached through a contract.
- `e2e/`, `tools/`, `deploy/` and `docs/` stay at the root. `e2e/apps/` runs each app in isolation, `*.owner.browser.ts` checks real single-owner packages locally, and the bundled scenarios cover what crosses apps. [Tooling languages](ci.md#tooling-languages) says what `tools/` and `deploy/` hold.

Each restructuring issue under [#564](https://github.com/burdick-dev/prism3d/issues/564) moves the code it touches and updates the size budget, coverage paths and CI job selection that name the old paths. There is no separate move of everything at once.

### Where today's crates go

| Today | Goes to | Cargo member |
| --- | --- | --- |
| `crates/prism3d`: `printers`, `prusa`, `jpeg`, and the printer power bindings in `home_assistant` | `apps/printers/service` | `printer-service` |
| `crates/prism3d`: release composition | `host/` release entry point | `prism3d` |
| `crates/home-assistant` | `host/service` | part of `prism3d-host` |
| Production queue | `apps/production/service` | `production-service` |
| `crates/identity` | `host/service` | part of `prism3d-host` |
| `crates/ai` | `host/service` | part of `prism3d-host` |
| `crates/filament-service` | `apps/filament/service` | `filament-service` |
| `crates/filament` | `shared/filament` | `filament` |
| `apps/projects/service` | `apps/projects/service` | `project-service` |
| `apps/projects/service`: reusable location management and filesystem and S3 operations in `library/settings` and `library/storage` | `storage/service` | Storage library |
| `crates/test-support` | `shared/test-support` | `test-support` |
| `crates/contracts`: what one service offers another, and the stand-ins tests use for it | `shared/contracts` | `prism3d-contracts` |

- Each release builds one application executable. The service entries above are independently testable libraries, not processes. A module receives the contracts it needs, never another module's database pool.
- The printer service implements [Machines](../adr/0010-running-services.md#machines-and-capabilities). The app folder and product still use **Printers**. Model equipment identity and availability once, not once per process it can perform.
- Production runs inside the full bundle. The [read-only queue](production-queue.md) is registered now. [#569](https://github.com/burdick-dev/prism3d/issues/569) tracks the rest of the [module boundary](../adr/0010-running-services.md#the-services).
- `designs` in `apps/projects/service` is My Designs. It stays with the project service until its ownership is decided ([ADR 0023](../adr/0023-project-app.md#personal-work-is-not-project-membership)). Artifact inspection and the protected-input adapter are also Projects responsibilities: they identify and retain existing inputs, not prepare plates.
- What a service needs in order to trust the caller the host verified is a contract, so it moves from `crates/identity` to `shared/contracts`.

### Where today's web folders go

| Today | Goes to | Web member |
| --- | --- | --- |
| Workshop fleet, printer editing, cameras, overlays, timelapses and printer history | `apps/printers/web` | `@prism3d/printers` |
| Filament pages, elements and tests (moved from `web/src/filament/`) | `apps/filament/web` | `@prism3d/filament` |
| Projects pages, elements and tests (moved from `web/src/projects/`) | `apps/projects/web` | `@prism3d/projects` |
| Production's screens, which [#572](https://github.com/burdick-dev/prism3d/issues/572) builds | `apps/production/web` | `@prism3d/production` |
| [Automations](../adr/0010-running-services.md#user-defined-automations) editor, preview and run history | `apps/automations/web` | `@prism3d/automations` |
| `web/src/settings/`: the page and the common sections | `apps/settings/web` | `@prism3d/settings` |
| `web/src/settings/`: a section one app contributes, such as `projects/` or `spoolman/` | that app's `web` folder | that app's member |
| `web/src/sign-in/`, `brand/`, `App.tsx`, `main.tsx`, `access.tsx`, the `shell*` and `sidebar-*` files | `host/web` | `@prism3d/host` |
| `tokens.css`, `styles.css`, `ui.tsx`, the dialog, picker, drop-zone and appearance files, and `web/src/__tests__/` helpers | `shared/web` | `@prism3d/shared` |

My Designs remains in `apps/projects/web` under its existing access rules until its ownership is decided. `web/projects/` is the release entry for bundled and trusted-host fixture packaging, not a second Projects app: it verifies access and places the Projects or Settings publication inside the existing frame.

Moving code into this layout changes no screen, so it needs no Figma work. A change to the navigation or to what a screen shows goes to the Figma thread first ([which designs to use](../design/README.md#which-designs-to-use)).

A top-level file in `web/src` that this table does not name goes with the one app that uses it, or to `shared/web` when more than one does. The root `package.json` becomes the web workspace root. [#550](https://github.com/burdick-dev/prism3d/issues/550) sets the toolchain for these members.

## Server modules

The server is grouped by domain, and each module has one job.

`host/service` owns the shell, shared settings, session checks and the adapters for the versioned Host contracts. Its sign-in implementation (`prism3d-identity`) is not linked into `printer-service`. The release supplies installed app routes; the no-build workshop fallback is a Printer route, which only runs after Host admits the page.

`apps/printers/service` (`printer-service`) initializes the catalog and change feed, resumes the one session registry and owns the equipment routes and workers. Tests can start it with explicit identity, source configuration and provider ports and a disposable database, without a Host listener, Settings, or another app. The legacy Production fixture contributes a transfer continuation for authorization and durable receipts. Only the printer session can perform device I/O, and the released queue does not send any commands.

The bundle still uses the existing shared Postgres schema. Until its owners have separate stores, the release's compatibility adapters keep the existing same-transaction grant and configuration fences. Host v1 admission is not such a fence, nor is a decision cached in a stream; the current identity must be rechecked. Filament and Printers read the configured source through Host v1 without the Settings screens. Existing Caddy routing and private listeners are unchanged.

| Module | Owns |
| --- | --- |
| `prism3d::app` | Release state and app route registration. No domain logic. |
| `error` | `ApiError`. A handler returns it instead of building a status, and every 500 is logged where it is created. |
| `prism3d_host::pages` | The built shell, page admission and the Settings fallback. |
| `prism3d_identity::sign_in` | The local host's passkeys, providers, login, profile grants and sign-in policy. Handlers use `prism3d_identity::Host`, never printer state. |
| `printer_service` | Equipment route admission, printer protocols, sessions, cameras, readings and history; catalog enrichment and profile-scoped fleet and camera preferences. |
| `production-service` | Owner database for grouped plate requests and reservations; the bundled queue reads progress. No printer connections, machine history writes or direct access to Projects storage. |

Inside `printers`:

- `protocol` lists the protocols. A new protocol is one `Protocol` variant, one module beside `moonraker`, and a migration that allows the new value. Handlers, the session, and the store do not change.
- `status` is what a printer reports, in terms that do not depend on its protocol. Protocol modules translate into these types. Nothing outside a protocol module sees a Moonraker object name.
- `session` owns a printer's connection. There is one task per printer, and only that task talks to the printer.
- `store` is the only code that reads or writes the `printers` table.
- `http` holds the handlers. They validate input, call `store` and `protocol`, and answer. They hold no SQL and no protocol details.

## Web screens

Apply the [element model](../adr/0008-frontend-composition.md#element-app-and-release) as each app moves from [today's web folders](#where-todays-web-folders-go). Each app's `web/` owns its build, manifest, pages, elements and tests. It must build and run in a bare host without the shell or another app.

A page is a thin layout. It chooses and places elements, passes route values and responds to navigation events. It does not fetch a list, distribute records to children or manage their writes. A list that needs data is itself an element.

Give each Lit element a folder named for its job. Keep together:

- Its unique app-prefixed tag, attributes for IDs and simple values, properties for richer inputs and DOM events for outcomes. Do not expose another element's internals.
- Its data needs, rendering and behavior. Read and write through the [shared runtime](../adr/0020-server-data-and-change-stream.md#reading-and-writing). Share resource definitions within the owning app. Use a Lit reactive controller to release subscriptions when the element disconnects or changes records.
- Its light DOM stylesheet, [loaded before the module](../adr/0008-frontend-composition.md#loading-a-published-element) from the URL in the app manifest, not Lit `static styles`. Use shared tokens and keep IDs unique across instances. Qualify selectors with the tag and target only owned classes or direct children. A broad descendant selector can restyle a nested element. Only shared rules belong in `styles.css`.
- Its [component tests](testing.md#web-component-tests) and fixtures in `__tests__/` beside the code. The new workspace shares a Lit DOM setup under `shared/web/__tests__/`; the React suites still use `web/src/__tests__/`.

For example, Filament publishes its spool element in its manifest. A printer card asks the runtime to load that tag and passes a spool code. The card neither reads the spool nor imports Filament. The element and its CSS, data access and tests stay in Filament, not `shared/`.

### Publishing elements

An app declares its folder ID, routes, sidebar entries, Settings section IDs, published tags and optional app dependencies in `manifest.json`. A route names a tag published by that app. During the migration, a `legacy: true` route supplies a sidebar destination without claiming that the old screen is a published element. It does not register or authorize the HTTP route. A sidebar entry uses one of the app's routes. Dependencies name apps, not modules; they need not be installed in the bare host.

Use the [shared app Vite configuration](../../shared/web/app.config.ts). For each `<app>-<job>` tag, it builds `src/elements/<job>/<job>.ts`, whose named `element` export is the custom element class. The class renders in light DOM and imports its companion stylesheet. Do not call `customElements.define` from the entry: the host registers the published tag. The build derives the module name `@prism3d/<app>/<job>` and writes the actual JS and CSS paths into `dist/manifest.json`. It rejects a missing entry or stylesheet, a tag or route conflict, or bundled Lit. The build and the host both reject invalid declarations.

Every selector in the emitted stylesheet starts with the published tag. Target the element itself, a direct child (`sample-record > h2`), or one descendant marked with an element-owned class (`sample-record .sample-record-caption`). Write flat selectors, including inside `@media`, `@supports` or `@container`. Do not use sibling combinators, global at-rules, `::part` or `::slotted` in an element stylesheet. The build rejects extra CSS assets outside the manifest and checks selector scope; review still checks that the class belongs to the element and that colors and typography use shared tokens.

The bare host reads the chosen app's **built** manifest. It uses an import map, waits for the stylesheet before importing the module, registers the tag and reuses the same load for subsequent placements. To try a different app, build it, then run `PRISM3D_BARE_APP=<app> bun run --filter @prism3d/host build`. The default is the sample. Run the preview with the same app selection; it never installs that app's dependencies or draws release navigation or Settings.

Use `createRenderRoot()` to return the element itself instead of Lit's default shadow root. The bare host registers published tags with the browser's shadow feature disabled, so it rejects both open and closed roots at placement. This is a browser check, not a TypeScript lint or a sandbox for app code.

### Composing Settings

`settings-page` is the `/settings` route. The host supplies verified access, the ingress path, its existing capability flags, and the installed apps' `settingsSections` declarations through [`SettingsContext`](../../shared/web/src/settings.ts). Those declarations name published tags in the owning app's manifest. The document runtime places each contribution through its publication. Do not import the owning app or probe an endpoint to decide whether it is installed.

Settings owns General, category and bookmark navigation, and how long a visit keeps its editors mounted. An owner gets `SectionContext`: use `visible` to suspend hidden dialogs or activity, and report an unavailable section without changing release membership. A category switch does not save a draft. A session replacement discards drafts and outstanding work. Owner elements still own their reads, writes, and permission-specific controls. Keep the canonical category IDs separate from their labels; in particular, `category=projects` is **Library**.

### Reading and writing through the runtime

The document host calls `installRuntime` from `@prism3d/shared/runtime` once. It supplies the validated ingress prefix and installed app IDs and API directories separately from the apps' reachability. The import map points the host and published elements at the same runtime module, including its one copy of Query Core. A route layout does not install the runtime again.

The host reads permissions with `readAccess` and publishes the current verified `{ epoch, access }` with `setSession`. On sign-out or lost access it supplies `null`. Changing the permission snapshot or epoch clears the old query client, closes its streams and cancels its reads. The preview exposes a profile, grant version and grants, not a cookie ID. The host advances the epoch on a known session replacement, even for the same profile; this cannot detect a silent cookie rotation with the same preview. The server still authorizes each request. Keep any existing app-specific precondition, such as Filament ingress's `X-Filament-If-Profile`, in the owning API adapter.

An app defines its own `DataOwner`, resource keys, reads, and mutation outcomes. Keys are relative to the owner; the runtime prepends its ID. The app's `DataOwner` maps the named SSE notices it understands to resource key prefixes and uses the app's existing event endpoint. `open`, `error` and `reset` belong to the runtime. An event restarts matching in-flight reads; open and reset restart only the owner's active reads, including a first read with no answer yet. A drop keeps its queries stale until recovery. The browser handles ordinary SSE reconnects; the runtime replaces a terminally closed connection while it still has readers. Unsubscribe the last reader and the runtime closes the stream and cancels any pending reconnect.

An element binds the current resource to a `ResourceController` in `willUpdate`. The controller releases its previous subscription on an input change or disconnect. Render the last answer while it refreshes, and show a freshness warning with that answer when the read fails. A missing app has a distinct result without any network request. Unchanged JSON data does not schedule another render.

Mutations use the same owner-relative record key across all writes for that record. They return the app adapter's outcome and never retry automatically. The adapter decides which outcomes require refresh, and only a full answer can replace a matching read value. Sign-out or a switch rejects old pending writes locally; it cannot undo a request that already reached the service.

Printers builds its own Workshop, timelapse, plate-check and streaming-overlay route elements. The release entry admits the existing routes and places the matching publication; it does not contain these screens. The Workshop layout switches between the fleet and editor, leaving reads, writes and media lifetimes to those elements. From the repository root run `bun install --frozen-lockfile`, then from `web/` run `bun install --frozen-lockfile` and `bun run build`. For the existing Vite dev servers first run `bun run build:elements` from `web/`. They use the same built publications; restart the dev server after rebuilding an element. See the [bare Printers browser proof](../../e2e/printers-bare.md) for the app without release navigation, Settings or peers.

Printers requests the spool from Filament's `/filament/assets/` publication only when it has an identified spool to show. Filament's Weight card places the same publication by spool code. The runtime shares the spool snapshot across detail, Weight and the printer card while keeping it separate from the shared printer list.

The release document in `host/web` supplies one installed-app manifest to the Lit frame and element loader. Its native import map uses the same publications; JS and CSS remain on the app asset surfaces. Settings is a publication in each release and reads section declarations from installed owner manifests. An installed owner can report an unavailable section without changing release membership. Compose and Helm use the same Projects profile for routing and for the Host document: omitting Projects removes its destinations and contributions; a Projects outage does not uninstall it.

The existing proxy still admits requests and the app servers still recognize their own routes. In the bundle, the proxy hands off a successful, marked HTML entry to the Host; redirects, denials, missing files and API responses remain with their owners. Standalone Filament and Home Assistant read one bounded HTML entry at startup; only older builds that predate the release manifest fall back to `index.html`. Home Assistant applies its server-validated ingress prefix to the entry and publications. The Lit frame and sign-in have no app screens. Adapters still place the existing React owner screens until those migrate; [#558](https://github.com/burdick-dev/prism3d/issues/558) removes the remaining React bridges and temporary test composition.

Filament publishes its inventory layout and screens from one build. The same publications run in the bare host, the workshop, standalone Filament and ingress; the host adapters supply the appropriate frame and session without owning inventory reads. Workshop's `printer`/`removed` events still carry list updates, not generic invalidation notices; the Workshop applies and replays those payloads as described in [ADR 0020](../adr/0020-server-data-and-change-stream.md#the-workshops-stream).

### Worked example: the bare-host sample

[`apps/sample/web/manifest.json`](../../apps/sample/web/manifest.json) declares the demo route, sidebar entry and the published `sample-record` tag; Settings sections and app dependencies are empty. **Show sample-record** places an instance. Choosing it again places another instance without loading the module and stylesheet again.

The host sets `record-id="demo"` and supplies a fixture transport to the document runtime. The element owns loading, empty, failed and signed-out states, and ignores stale reads when the ID changes or the element is removed. It emits `sample-record-selected` with `{ recordId }` on selection. A caller uses that event and the public inputs rather than reaching into the element's DOM or importing its files. The sample resource and transport are test fixtures, not workshop APIs; remove them with the sample in [#558](https://github.com/burdick-dev/prism3d/issues/558), not the runtime.

From the repository root, run `bun install --frozen-lockfile`, `bun run build:bare`, then `bun run --filter @prism3d/host preview --host 127.0.0.1`. Open the local URL printed by Vite. Run `bun run test:elements` for role/label tests. The build runs TypeScript, Lit template analysis, and dependency checks. `python3 -m tools.ci.lit_build` proves the build and lint gates reject broken examples in a disposable copy. None of these steps replaces or serves the existing builds under `web/`.

## What review rejects

- An import from one app's folder into another's. Move the code to `shared/`, or reach it through a contract.
- New code added outside the [repository layout](#repository-layout) when its app has already moved.
- A handler that runs SQL itself, or builds a protocol request.
- A protocol detail, such as a Moonraker object name or a Bambu field, outside that protocol's module.
- A module or component with two jobs. If describing what it owns needs "and" between unrelated things, it is two modules.
- A new `match` on the protocol outside `printers/protocol.rs`.
- A 500 returned without going through `ApiError`, which means it is not logged.
- A page that loads or caches data, or an element that needs a page hook, the shell or the Settings screens to work.
- Reaching into another element's markup, state or implementation modules, or copying a published element into its consumer.
- A shadow root, element styles that affect unrelated controls, or a private request cache or change stream per element.
- Copying a helper instead of moving it somewhere both callers can use it.

## Why

These rules keep each part replaceable on its own. A second protocol should not touch sign-in. A settings section should not touch the workshop screen. The service should stay easy to read when there are many printers and many screens. The aim is the same as SOLID's single responsibility and CUPID's domain-based, composable properties, applied to this code rather than as general slogans.
