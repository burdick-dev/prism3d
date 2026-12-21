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
- A shell by route, with filament, the slicer, and CAD as module-federation remotes
- Each area as its own site and its own sign-in

## Decision Outcome

Chosen option: "A shell by route, with filament, the slicer, and CAD as module-federation remotes", because the phone can open filament directly and the shell can still include it.

The shell at `/` owns the session and the workshop screen: connect a printer and watch its job. Settings is `/settings`. The filament app is its own build at `/filament`, and the filament service serves it. The phone and the desk both open the filament app there, and the shell's Filament link goes there. The filament build draws the same Prism3D frame as the shell, so moving between them looks like one site. The proxy sends a browser without a session to sign-in, and sign-in returns it to the same page. The slicer and CAD are module-federation remotes, loaded when their routes open.

The filament build becomes a module-federation remote when the shell first shows a filament part inside another screen, such as the spool on a printer card (#12). It exposes that part, not the whole app.

A frontend calls the API of the service that owns the data. It does not hold a printer connection, a database, or its own sign-in. The workshop shell is not itself a federation remote.

WebAssembly is the slicer engine and the CAD kernel, each loaded in a worker. It is not the page, and it is not a second remote.

The frontends are served on this one origin by the ingress. They are not separate sites. [ADR 0010](0010-running-services.md) records which processes back them.

The workshop screen is React. Bun installs dependencies, runs the scripts, and runs the tests. Vite builds the bundle, so the shell can later load the filament app, the slicer, and CAD as module-federation remotes. This names the toolchain. It does not choose the layout, type, or color.

### Consequences

- Good, because the filament app can ship, and be opened on a phone, without recompiling the printer screen.
- Good, because the slicer and CAD bundles can change without rebuilding the workshop screen.
- Bad, because the frontends do not share Rust types with the services.
- Bad, because the shell and the remotes share a federation contract.

### Confirmation

Review rejects a workshop page compiled to WASM, an iframe composition, a second origin, a second sign-in, or a frontend that opens its own printer connection. Review also rejects making the workshop shell a federation remote. The filament app, the slicer, and CAD are the remotes.

Review also rejects a second UI framework for this screen, Bun's bundler in place of Vite, a second filament page inside the shell, and a bundled filament build that draws its own sign-in or its own frame.

Standalone [Filament](0022-filament-product.md) and [Projects](0023-project-app.md) use the shared shell components with their own destinations and branding. The host supplies identity and Settings. Home Assistant embedding the application through Supervisor ingress is not an iframe between workshop areas. Resolve application routes, assets and API calls under the ingress prefix; never use a session-specific ingress path as a permanent label address.

## Pros and Cons of the Options

### One Rust screen compiled to WASM

- Good, because the screen and the server could share types.
- Bad, because the printer page would pay for a toolchain that only the slicer needs.

### Every screen loaded by module federation

- Good, because any screen could ship without rebuilding the shell.
- Bad, because the workshop shell would take on a bundler contract it does not need.

### A shell by route, with filament, the slicer, and CAD as module-federation remotes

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

In the bundled shell, **Library** and **Workspace** replace the single Projects link. They are destinations in the same Projects build, not separate deployments or sign-ins. Library opens the project list; Workspace opens the signed-in person's **My Designs**. This lets someone return to active work without treating every project they can read as work in progress.

Keep both destinations under `/projects` and their Projects APIs under `/api/projects`. A new top-level proxy path would duplicate the [profile check and sign-in return](0015-filament-service-process.md) for no change in service ownership. Do not redirect the old Discover entry point to the new Library default. Preserve deep links on direct loads and history navigation; the [navigation rules](../design/projects.md#library-and-workspace) specify their destinations.

Standalone Projects uses the same Library and personal work views without depending on workshop services. The shared Production Queue is a separate Prism3D workflow, not a second personal list. Expose it and the optional tools only when available. See [ADR 0023](0023-project-app.md#personal-work-is-not-project-membership) for the data boundary.

### One slicer interface, two execution locations

> WebAssembly is the slicer engine and the CAD kernel, each loaded in a worker.

~~WebAssembly is the slicer engine and the CAD kernel, each loaded in a worker.~~

The first slicing engine runs as a server job in `project-service` ([#32](https://github.com/burdick-dev/prism3d/issues/32)). A later browser engine runs in a WebAssembly worker behind the same interface ([#364](https://github.com/burdick-dev/prism3d/issues/364)). Both use the same preparation and review UI. A local failure is not consent to upload the input to the server. The browser CAD kernel still runs in a worker. Neither engine is the page.
