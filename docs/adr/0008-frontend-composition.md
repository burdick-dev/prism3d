# Offer the workshop as frontends on one origin

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How can a printer card show a spool from Filament without bundling Filament into Printers? How does the card keep working without Filament? Which parts of the workshop belong in WebAssembly?

## Decision Drivers

- The phone and the desk both open the filament app at `/filament`.
- The slicer and a browser CAD kernel are heavy computations. The printer page is not.
- Settings is a primary screen, not a panel inside the printer page.
- One sign-in covers every frontend.

## Considered Options

- One Rust screen compiled to WASM
- A shell by route, with each area as an isolated app
- Each area as its own site and its own sign-in
- For the elements: Lit, restructured React, Svelte, Solid or Stencil
- For loading across apps: native modules with an import map or module federation

## Decision Outcome

Chosen option: **a shell by route, with each area as an isolated app**. Build the screens from Lit custom elements. Load a published element on demand from its owning app with native `import()` and an import map. This lets a phone open Filament directly and Printers use just the spool on a card.

### Element, app and release

- An **element** does one job. Given a spool code, the spool element reads that spool, follows its changes and renders it. It brings its own styles and tests. A page is a layout: it places elements, passes identifiers from the route and handles navigation. It does not load, store or refresh their data.
- An **app** owns its pages and elements, source folder, build, tests and manifest. The manifest lists routes, sidebar destinations, Settings sections, published elements and the other apps it can use. Each [app in the release model](0010-running-services.md#the-apps), including [Automations](0010-running-services.md#user-defined-automations), builds and runs tests alone. No app imports another app's code. Only published elements and APIs cross that boundary.
- A **release** is the host plus a [chosen set of apps](0006-helm-and-compose.md). The host is not an app. It supplies sign-in, the session, shared configuration, the runtime and the shell. The shell draws the frame and sidebar from the installed apps' manifests and the person's grants. It owns no workshop screens.

Every release includes Settings. It owns the common sections and shows the sections installed apps contribute. Apps read shared configuration through the runtime and app-specific configuration through the [owning service's API](0011-settings.md), never from Settings. They work without the Settings screens. Every release also includes Help, which shows the help pages installed apps contribute ([ADR 0030](0030-help-and-published-docs.md)).

For development and tests a bare host supplies only the runtime and configuration. It runs one app without the shell or any other app. That is not a release.

### The element contract

An app publishes each element under a unique tag prefixed with the app's name. The contract is attributes for identifiers and simple values, properties for richer inputs, and DOM events describing what happened. A caller uses that contract, never the element's internal state, markup or modules. The element handles loading, empty, failed and signed-out states. A [Lit reactive controller](0020-server-data-and-change-stream.md#reading-and-writing) follows the data for the current inputs and releases subscriptions when they change or the element disconnects.

Only Prism3D's own frontends host these elements. They are not Home Assistant dashboard cards or a public component library. Use light DOM, not shadow DOM: the host controls the shared styles and tokens, and labels and ARIA references stay in the same document tree. This does not supply accessible names, unique IDs or keyboard behavior; [test those](../development/testing.md#web-component-tests). For containers that simply surround arbitrary content, use HTML and CSS or native `<dialog>`.

Lit does not apply `static styles` to light DOM. Publish a stylesheet with the element. A tag selector alone does not isolate nested elements: target the element's own classes or direct children, not every button or label below the tag.

### Loading a published element

1. The release supplies the host with each installed build's manifest, not its source. On each document request the host reads those local manifests. It serves the shell HTML with an inline import map before any module script or module preload. It prefixes module and stylesheet URLs with the Supervisor ingress path when present. The bare host does the same for one app without drawing the shell.
2. The map resolves each published module name to its owner's URL. App builds leave Lit and the shared runtime out of their bundles. Each resolves to one shared copy per browser document. Navigating to another page layout in that document does not recreate the runtime or its cache. A reload or a new tab starts a new document.
3. On first placement the host's loader adds a `<link rel="stylesheet">` for the element's manifest URL, waits for it to load, then imports the mapped module to register the tag. Reuse the same load for repeated placements. For a spool on a printer card, Printers supplies the spool code; Filament serves the styles and module. Neither Printers nor the host bundles Filament or starts its whole app.

If an app is not installed, omit its destinations, sections and optional controls. Make no request for it. Where a reference remains, distinguish “not installed” from an outage. If an installed app's manifest, stylesheet, module or API fails, report unavailability only where that app is needed. Keep the shell and unrelated features, including the rest of the printer card, working. After a manifest or module failure, reload the document to get a fresh map and module load. Do not rely on patching the map or retrying a failed import in place.

This is build isolation, not a security sandbox. The host knows what is installed independently of whether an app answers. Loading code does not grant access to data: the owning service checks each request. The loader does not choose how change events travel.

### Routes and engines

Keep one origin and one sign-in, returning to the requested page. In the bundle, Printers owns `/`, Settings `/settings` and Filament `/filament`, the same address the phone opens directly. Projects owns [Library and Workspace](#two-destinations-in-the-projects-frontend). Printers by Prism3D, [Filament by Prism3D](0022-filament-product.md) and [Projects by Prism3D](0023-project-app.md) use the same shell with their own destinations and branding.

Today the [proxy](0015-filament-service-process.md) sends `/filament` to the filament service for HTML as well as assets. With the Lit shell, the host serves the document for installed app routes, including `/filament` and its deep links, in both bundled and standalone releases. The owning builds still serve modules and styles under `/filament/assets/` and `/projects/assets/`. Keep the existing admission and profile checks, sign-in returns and API routing. An unknown path or missing asset is not a request for the shell.

Resolve navigation and API calls under the same Home Assistant Supervisor ingress prefix as the document's assets. Never use a session-specific ingress path as a permanent label address. Embedding the release through Supervisor ingress is not an iframe between apps.

Production is bundle-only. It owns plate preparation, the slicer, CAD and the queue. Compose its tools from small elements such as a viewport, object list and toolbar over [one engine session](#one-worker-per-open-model-session), not iframe panels or one engine per element. Load browser engines on demand in WebAssembly workers, not as pages. [The first slicing job runs on the server](#one-slicer-interface-two-execution-locations). Production's [backend module](0010-running-services.md#the-services) runs inside the bundle executable.

### One worker per open model session

The app that opens a model owns its session. It opens a dedicated module worker on demand and lends the same session handle to the viewport, object list, toolbar and other elements that need that model. Their rich input is a handle, not the worker, a copy of the scene, or an engine implementation. The worker owns the model and serializes commands that change it. The app closes the session when the model closes or access changes, terminates the worker and discards any pending results. Route layouts place elements; they don't fetch geometry or keep the model in sync.

Use the [runtime's notification pattern](0020-server-data-and-change-stream.md#reading-and-writing) for the session: small read-only snapshots, commands and an unsubscribe function. The session adapter relays the latest worker snapshot to each subscriber; a Lit reactive controller binds on connection, rebinds if the handle changes and unsubscribes on disconnect. Subscribe to the values an element actually displays; do not send the mesh with each update. A local engine session is not a server resource: do not put it in the document's Query Core cache, invent an SSE endpoint or install a second runtime. API-backed pickers and server jobs keep using the document runtime.

Start with typed commands and snapshots over `postMessage`. Include identities when replies can race a replaced input, render target or session; late results must not update a new model. Transfer large buffers only when the sender can give up ownership. Keep commands bounded and yield between chunks if the same worker must respond to camera input during computation. Moving a monolithic call off the main thread keeps the DOM responsive, but cannot make that same worker acknowledge commands, redraw or cancel while the call is blocked.

Prefer transferring a fresh canvas with `transferControlToOffscreen()` and drawing in the model worker when its render context is supported. The viewport owns DOM input, focus, sizing and the canvas lifetime. The worker owns the render target after transfer. Detach the target on teardown; attach a new canvas on remount or after a failed transfer that has already taken ownership. If direct rendering is unavailable, the smallest fallback is bounded draw data from the same worker and drawing on the main thread, not running the engine there. Use it only if a real workload fits that budget. Otherwise show preview unavailable without disabling unrelated controls. Do not silently upload a model or busy-loop retries if a local session fails.

Publish the viewer once and place that tag through the manifest loader from Production (slicer and CAD), Projects and a printer plate preview. A placement supplies its own session and chooses which commands to expose; merely loading the viewer does not load a slicer or CAD kernel. Keep the provider optional in release sets that don't have it. [#557](https://github.com/prism3d-app/prism3d/issues/557) tests the seam with a stand-in worker, not a decision on the permanent publisher, engine, context type or binary format.

### Composing the slicer's pickers

Use the publisher-owned printer picker from Printers, spool picker from Filament and file browser from Projects when each is available. Load their published tags through the same runtime placement path, pass identifiers or selection constraints through public inputs, and handle their DOM selection events. Production turns selected identifiers into its own commands; the pickers own their reads, permissions and selection state, and never receive the engine handle. These are placements to make when those apps publish the elements, not new picker contracts in this decision. Omit optional controls for apps that are not installed; report an installed publisher failing only at its placement. Do not import picker internals or duplicate pickers in Production.

Bun installs dependencies, runs scripts and runs tests. Vite builds the bundles. The [release builds](../development/code-structure.md#web-ownership) load publications across installed apps through the manifest and import map.

### Consequences

- Good, because the filament app can ship, and be opened on a phone, without recompiling the printer screen.
- Good, because the slicer and CAD bundles can change without rebuilding the workshop screen.
- Bad, because the frontends do not share Rust types with the services.
- Bad, because the builds must agree on tag names, the shared runtime and the manifest format. Light DOM also makes an unscoped style a risk to other elements.

### Confirmation

Review rejects an import across app folders, a copy of another app's element, a page that owns data logic, or an app that cannot be built and tested alone. Reject a slicer or CAD app outside Production, a page compiled to WASM, iframe composition, a second origin or a frontend that opens its own printer connection.

Review also rejects a second UI framework, Bun's bundler in place of Vite, a second Filament page inside the shell, or an app that draws its own sign-in or frame.

[#550](https://github.com/prism3d-app/prism3d/issues/550) defines the build and manifest contract and bare host. Fail the build on duplicate or wrongly prefixed tags and on a second copy of Lit or the runtime. [#553](https://github.com/prism3d-app/prism3d/issues/553) integrates the shell document and import map with the release host and proxy.

[#552](https://github.com/prism3d-app/prism3d/issues/552) proves the spool and printer card together, including Filament not installed, an installed app failing to load, and recovery after reload. Measure startup, first screen on a phone and telemetry updates. Keep the behavior asserted by existing component and browser tests.

[#557](https://github.com/prism3d-app/prism3d/issues/557) uses two separately built app layouts and the same published viewer with no release shell. The [local browser proof](../../e2e/fixtures/viewport/README.md) records what Chromium exercised and what it did not establish. The fixtures have no release entry. Under [#558](https://github.com/prism3d-app/prism3d/issues/558), retire them once real app suites cover the same publication, command/subscription, rendering and failure behavior; keep that coverage rather than a demo.

## Pros and Cons of the Options

### One Rust screen compiled to WASM

- Good, because the screen and the server could share types.
- Bad, because the printer page would pay for a toolchain that only the slicer needs.

### A shell by route, with each area as an isolated app

- Good, because the phone opens filament directly, and the shell still includes it at a desk.
- Bad, because a shared visual change touches more than one build.

### Each area as its own site and its own sign-in

- Good, because each area could be opened on its own origin.
- Bad, because the session and the spool would have to be stitched back together.

### Implementing elements

- **Lit** has a small runtime and a stable API. Its native unit is already a custom element; the same tag works inside its app and in another app's page. We still have to manage subscriptions and light DOM styles.
- **Restructured React** could keep today's tooling and move reads out of pages, but publishing a component as an independent tag would also require a mounting adapter and the rendering runtime.
- **Svelte** can compile components to custom elements, but then the public element wraps a component with its own lifecycle.
- **Solid** offers fine-grained updates, but needs an adapter to expose its components as custom elements.
- **Stencil** produces native custom elements, but adds a compiler and build conventions for distributing components we use only in-house.

### Loading across apps

- **Native modules with an import map** keep the consumer build independent of the provider. The browser resolves the shared dependencies; we must supply the map and handle missing modules.
- **Module federation** can provide the same isolation and negotiate shared dependencies, but ties builds to a remote loading and sharing protocol. Isolation is the requirement, not federation. The host already knows the installed builds, so it can map their modules directly.

### Rendering and messaging in the worker

- **Transfer the canvas to the model worker** to keep pixels and model in one place. It needs renderer support in that worker and a new canvas if ownership has already moved. It shares the model worker's scheduling budget.
- **Keep the canvas on the main thread** and receive bounded draw data. This preserves worker ownership of the model and supports more browsers, but drawing, cloning and uploads can compete with input on large scenes. Worker-produced `ImageBitmap` frames are another option if transferring each frame is affordable and frame lifetimes and backpressure are bounded.
- **Use a separate render worker** if the model worker can't yield during meaningful work and the renderer needs to keep moving. That buys independent scheduling at the cost of synchronizing geometry, versions and ownership. Don't add it for a stand-in that can yield.
- **Typed `postMessage`** keeps the ownership and failure boundary explicit. An RPC layer can reduce call boilerplate but does not remove transfer costs or turn long synchronous work into cancellable work. Shared memory adds cross-origin isolation, synchronization and ingress compatibility requirements; don't require it without evidence that copying or transfer is the bottleneck.

## More Information

This record decides the frontends that [ADR 0001](0001-runtime-baseline.md) and [ADR 0003](0003-compile-time-crates.md) point to. The filament service owns the spool. The filament app does not. [ADR 0009](0009-sliced-file-event.md) records the slicer handoff. [ADR 0011](0011-settings.md) records the settings screen.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

### Two destinations in the Projects frontend

The bundled shell shows **Library** and **Workspace** in place of a single Projects link, as two destinations in one Projects build. Workspace is not an app in the app map ([ADR 0010](0010-running-services.md)). Projects is one app, named Projects. Plate preparation, the slicer, CAD and the Production Queue belong to Production.

Where **My Designs** belongs, the private list Workspace opens, is not decided. Until it is, the list stays where it is: served by the `project-service`, under the same access rules, in bundled and standalone Projects.

Keep the canonical short routes (`/library`, `/library/discover`, `/library/import`, `/library/{id}` and `/workspace`), the legacy `/projects` aliases, and their labels until an approved design changes them. Today the proxy sends all of them, and `/api/projects/`, to the `project-service`. Keep the same [profile check and sign-in return](0015-filament-service-process.md) when the host serves the HTML. Do not add another top-level path for these pages. Do not redirect the old Discover entry point to the Library default.

Workspace is not Production's screen. `/workspace` opens My Designs and stays a Projects page. The approved design shows the Production Queue beside it when that workflow is available, and that placement stays until a design changes it. Who owns the queue's data is a boundary, not a change to the navigation. Production's own routes, and how its requests are authorised, are separate from Projects' profile check and are not decided here ([#569](https://github.com/prism3d-app/prism3d/issues/569), [#572](https://github.com/prism3d-app/prism3d/issues/572)). Preserve deep links on direct loads and history navigation; the [navigation rules](../design/projects.md#library-and-workspace) specify their destinations.

A structural refactor that changes no screen needs no Figma work. A change to the navigation, or to what a screen shows, goes to the Figma thread first ([which designs to use](../design/README.md#which-designs-to-use)).

Projects by Prism3D does not depend on Printers, Filament or Production. The shared Production Queue is Production's, not a second personal list, and is shown only where Production is installed. See [ADR 0023](0023-project-app.md#personal-work-is-not-project-membership) for the data boundary.

### Bundle-only Production placeholder

> Production's own routes, and how its requests are authorised, are separate from Projects' profile check and are not decided here.

~~Production's own routes, and how its requests are authorised, are separate from Projects' profile check and are not decided here.~~

[#572](https://github.com/prism3d-app/prism3d/issues/572) publishes a [Production placeholder](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/Prism3D?node-id=1157-3659) at `/production`. The Host lists it after Workspace and admits the page under `ViewProduction` (signed-in Member or Admin). It is available only in the bundle with Printers, Projects and a registered Production workflow. Other releases omit it from the document and return `404` for the route. It makes no Production API requests and does not replace any Workspace page or approve workflow controls.

### One slicer interface, two execution locations

> WebAssembly is the slicer engine and the CAD kernel, each loaded in a worker.

~~WebAssembly is the slicer engine and the CAD kernel, each loaded in a worker.~~

The first slicing engine runs as a server job managed by Production ([#32](https://github.com/prism3d-app/prism3d/issues/32)), not by Projects. A later browser engine runs in a WebAssembly worker behind the same interface ([#364](https://github.com/prism3d-app/prism3d/issues/364)). Both use the same preparation and review UI. A local failure is not consent to upload the input to the server. The browser CAD kernel still runs in a worker. Neither engine is the page.
