# Offer the workshop as frontends on one origin

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

Which parts of the workshop should be web frontends, and which parts should be WebAssembly?

## Decision Drivers

- The phone opens the filament app directly. The desk opens it from the workshop shell.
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

The shell at `/` owns the session and the workshop screen: connect a printer and watch its job. Settings is `/settings`. The filament app is its own build at `/filament`. The phone opens that address. The shell also loads it by module federation. The slicer and CAD are module-federation remotes, loaded when their routes open.

A frontend calls the API of the service that owns the data. It does not hold a printer connection, a database, or its own sign-in. The workshop shell is not itself a federation remote.

WebAssembly is the slicer engine and the CAD kernel, each loaded in a worker. It is not the page, and it is not a second remote.

The frontends are served on this one origin by the ingress. They are not separate sites. [ADR 0010](0010-running-services.md) records which processes back them.

The UI framework is chosen against the workshop screen. This decision does not name one.

### Consequences

- Good, because the filament app can ship, and be opened on a phone, without recompiling the printer screen.
- Good, because the slicer and CAD bundles can change without rebuilding the workshop screen.
- Bad, because the frontends do not share Rust types with the services.
- Bad, because the shell and the remotes share a federation contract.

### Confirmation

Review rejects a workshop page compiled to WASM, an iframe composition, a second origin, a second sign-in, or a frontend that opens its own printer connection. Review also rejects making the workshop shell a federation remote. The filament app, the slicer, and CAD are the remotes.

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

This amends the screen clauses of [ADR 0001](0001-runtime-baseline.md) and [ADR 0003](0003-compile-time-crates.md). The filament service owns the spool. The filament app does not. [ADR 0009](0009-sliced-file-event.md) records the slicer handoff. [ADR 0011](0011-settings.md) records the settings screen.

## Amendments

~~None.~~

### Amendment 1

- Date: 2026-12-06

This sentence is struck:

~~The UI framework is chosen against the workshop screen. This decision does not name one.~~

The workshop screen is React. Bun installs dependencies, runs the scripts, and runs the tests. Vite builds the bundle, so the shell can later load the filament app, the slicer, and CAD as module-federation remotes. The shell is still not a remote. WebAssembly is still the slicer engine and the CAD kernel, not the page.

This names the toolchain. It does not choose the layout, type, or color. Review rejects a workshop page compiled to WebAssembly, a second UI framework for this screen, and Bun's bundler in place of Vite.

### Amendment 2

- Date: 2026-12-11

These sentences are struck:

~~The phone opens the filament app directly. The desk opens it from the workshop shell.~~

~~The phone opens that address. The shell also loads it by module federation.~~

The phone and the desk both open the filament app at `/filament`. The shell's Filament link goes there. The filament build draws the same Prism3D frame as the shell, so moving between them looks like one site. The filament service serves the build. The proxy sends a browser without a session to sign-in, and sign-in returns it to the same page.

The filament build becomes a module-federation remote when the shell first shows a filament part inside another screen, such as the spool on a printer card (#12). It exposes that part, not the whole app. The shell is still not a remote.

Review rejects a second filament page inside the shell, and a filament build that draws its own sign-in or its own frame.
