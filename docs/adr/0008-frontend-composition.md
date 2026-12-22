# Offer the workshop as frontends on one origin

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

Which parts of the workshop should be web frontends, and which parts should be WebAssembly?

## Decision Drivers

- The phone and the desk both open the filament app at `/filament`.
- The slicer and a browser CAD kernel are heavy computations. The printer page is not.
- Settings is a primary screen, not a panel inside the printer page.
- One sign-in covers every frontend.

## Considered Options

- One Rust screen compiled to WASM
- Every screen loaded by module federation
- A shell by route, with each area as an isolated app
- Each area as its own site and its own sign-in

## Decision Outcome

Chosen option: "A shell by route, with each area as an isolated app", because the phone can open filament directly and the shell can still include it.

**The frontend apps** are Printers, Filament, Projects, Production and Settings ([ADR 0010](0010-running-services.md)).

- An app is an area of screens with its own source, build and tests. It can be built and tested alone.
- An app can be finer than a backend service, and does not need a service of its own. Settings has screens only.
- Apps are isolated. An app never imports another app's code. It reaches another app only through what that app publishes.
- The slicer and CAD arrive inside Production. They are not apps of their own.
- The shell belongs to the host, which is not an app. A release is the host plus a chosen set of apps ([ADR 0006](0006-helm-and-compose.md)).
- Settings is an app every release includes. It shows the sections each installed app contributes. An app's configuration, and what it needs in order to run, are separate from the Settings screens: an app works when they are absent ([ADR 0011](0011-settings.md)).

How one app's code is loaded into a page is not decided. Module federation is one candidate and is not required. [#549](https://github.com/burdick-dev/prism3d/issues/549) decides it, judged by the isolation it keeps, and rewrites the rest of this record, which still describes the React builds that exist today. No app is loaded into another app's page yet.

An app also runs in a bare host that supplies only the runtime and configuration, with no shell, no Settings and no other app. That is how an app is built and tested alone. It is not a release: a release always has the host, its shell and the Settings app.

The shell at `/` belongs to the host and owns the session. The Printers app owns the workshop screen: connect a printer and watch its job. The Settings app is at `/settings`. The filament app is its own build at `/filament`, and the filament service serves it. The phone and the desk both open the filament app there, and the shell's Filament link goes there. The filament build draws the same Prism3D frame as the shell, so moving between them looks like one site. The proxy sends a browser without a session to sign-in, and sign-in returns it to the same page. The slicer and CAD load when their routes open.

When one app's part is shown inside another app's screen, such as the spool on a printer card, the owning app publishes that part, not the whole app. [#552](https://github.com/burdick-dev/prism3d/issues/552) proves the first cross-app slice. How it is loaded is the open mechanism above.

A frontend calls the API of the service that owns the data. It does not hold a printer connection, a database, or its own sign-in.

WebAssembly is the slicer engine and the CAD kernel, each loaded in a worker. It is not the page.

The frontends are served on this one origin by the ingress. They are not separate sites. [ADR 0010](0010-running-services.md) records which processes back them.

The workshop screen is React. Bun installs dependencies, runs the scripts, and runs the tests. Vite builds the bundles. This names the toolchain. It does not choose the layout, type, or color.

### Consequences

- Good, because the filament app can ship, and be opened on a phone, without recompiling the printer screen.
- Good, because the slicer and CAD bundles can change without rebuilding the workshop screen.
- Bad, because the frontends do not share Rust types with the services.
- Bad, because the shell and the apps share a loading contract, which is not chosen yet.

### Confirmation

Review rejects an import from one app's code into another's, a slicer or CAD app outside Production, and an app that cannot be built and tested alone. Review rejects a workshop page compiled to WASM, an iframe composition, a second origin, a second sign-in, or a frontend that opens its own printer connection.

Review also rejects a second UI framework for this screen, Bun's bundler in place of Vite, a second filament page inside the shell, and a bundled filament build that draws its own sign-in or its own frame.

Printers by Prism3D, [Filament by Prism3D](0022-filament-product.md) and [Projects by Prism3D](0023-project-app.md) use the same shell with their own destinations and branding. The host supplies identity and configuration, and the Settings app supplies the Settings screens. Home Assistant embedding the application through Supervisor ingress is not an iframe between workshop areas. Resolve application routes, assets and API calls under the ingress prefix; never use a session-specific ingress path as a permanent label address.

## Pros and Cons of the Options

### One Rust screen compiled to WASM

- Good, because the screen and the server could share types.
- Bad, because the printer page would pay for a toolchain that only the slicer needs.

### Every screen loaded by module federation

- Good, because any screen could ship without rebuilding the shell.
- Bad, because the workshop shell would take on a bundler contract it does not need.

### A shell by route, with each area as an isolated app

- Good, because the phone opens filament directly, and the shell still includes it at a desk.
- Bad, because a shared visual change touches more than one build.

### Each area as its own site and its own sign-in

- Good, because each area could be opened on its own origin.
- Bad, because the session and the spool would have to be stitched back together.

## More Information

This record decides the frontends that [ADR 0001](0001-runtime-baseline.md) and [ADR 0003](0003-compile-time-crates.md) point to. The filament service owns the spool. The filament app does not. [ADR 0009](0009-sliced-file-event.md) records the slicer handoff. [ADR 0011](0011-settings.md) records the settings screen.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

### Two destinations in the Projects frontend

The bundled shell shows **Library** and **Workspace** in place of a single Projects link, as two destinations in one Projects build. Workspace is not an app in the app map ([ADR 0010](0010-running-services.md)). Projects is one app, named Projects. Plate preparation, the slicer, CAD and the Production Queue belong to Production.

Where **My Designs** belongs, the private list Workspace opens, is not decided. Until it is, the list stays where it is: served by the `project-service`, under the same access rules, in bundled and standalone Projects.

Keep the canonical short routes (`/library`, `/library/discover`, `/library/import`, `/library/{id}` and `/workspace`), the legacy `/projects` aliases, and their labels until an approved design changes them. The proxy sends all of them, and `/api/projects/`, to the `project-service` behind the same [profile check and sign-in return](0015-filament-service-process.md). Do not add another top-level path for these pages. Do not redirect the old Discover entry point to the Library default.

Workspace is not Production's screen. `/workspace` opens My Designs and stays a Projects page. The approved design shows the Production Queue beside it when that workflow is available, and that placement stays until a design changes it. Who owns the queue's data is a boundary, not a change to the navigation. Production's own routes, and how its requests are authorised, are separate from Projects' profile check and are not decided here ([#569](https://github.com/burdick-dev/prism3d/issues/569), [#572](https://github.com/burdick-dev/prism3d/issues/572)). Preserve deep links on direct loads and history navigation; the [navigation rules](../design/projects.md#library-and-workspace) specify their destinations.

A structural refactor that changes no screen needs no Figma work. A change to the navigation, or to what a screen shows, goes to the Figma thread first ([which designs to use](../design/README.md#which-designs-to-use)).

Projects by Prism3D does not depend on Printers, Filament or Production. The shared Production Queue is Production's, not a second personal list, and is shown only where Production is installed. See [ADR 0023](0023-project-app.md#personal-work-is-not-project-membership) for the data boundary.

### One slicer interface, two execution locations

> WebAssembly is the slicer engine and the CAD kernel, each loaded in a worker.

~~WebAssembly is the slicer engine and the CAD kernel, each loaded in a worker.~~

The first slicing engine runs as a server job ([#32](https://github.com/burdick-dev/prism3d/issues/32)). #32 was written with that job inside the `project-service`. Under the app map the slicer belongs to Production, so #32 needs reconciling with that boundary before it is built. Where the job runs is not settled here. A later browser engine runs in a WebAssembly worker behind the same interface ([#364](https://github.com/burdick-dev/prism3d/issues/364)). Both use the same preparation and review UI. A local failure is not consent to upload the input to the server. The browser CAD kernel still runs in a worker. Neither engine is the page.
