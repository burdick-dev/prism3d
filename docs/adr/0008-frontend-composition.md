# Compose the workshop UI by route, and use WASM for compute

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

Which parts of the workshop should be web frontends, and which parts should be WebAssembly?

## Decision Drivers

- The workshop screen, filament, and a later slicer change at different times.
- One sign-in and one spool must still cover every screen.
- The slicer engine is a heavy computation. The printer page is not.
- Day one is one screen: connect a printer and watch its job.

## Considered Options

- One Rust screen compiled to WASM
- Micro frontends composed by route on one origin, with WASM only for compute
- Webpack or Rspack module federation
- Each area as its own site and its own sign-in

## Decision Outcome

Chosen option: "Micro frontends composed by route on one origin, with WASM only for compute", because the screens can be built separately without a second session or a bundler runtime.

A shell on one origin owns the OIDC session and the routes. Each area is a frontend mounted by a route: the workshop screen first, filament later, and a slicer screen when that exists. A frontend is a static build. It calls the Rust API. It does not hold a printer connection, a database, or its own sign-in.

The frontends are served with the one Prism3D deployment. A later frontend may be built and versioned on its own, and still be mounted on this origin. It does not become a second service.

WebAssembly is for compute loaded by a frontend, such as the slicer engine in a worker. It is not the page.

The UI framework is chosen against the workshop screen. This decision does not name one.

### Consequences

- Good, because a filament screen can ship without recompiling the printer screen, and without a second copy of the spool.
- Good, because the slicer can be a WASM engine without forcing the rest of the UI through that toolchain.
- Bad, because the frontends do not share Rust types with the server.
- Bad, because day one still has to draw a shell boundary around a single screen.

### Confirmation

Review rejects a workshop page compiled to WASM, a module-federation host, an iframe composition, a second sign-in, or a frontend that opens its own printer connection.

## Pros and Cons of the Options

### One Rust screen compiled to WASM

- Good, because the screen and the server could share types.
- Bad, because the printer page would pay for a toolchain that only the slicer needs.

### Micro frontends composed by route on one origin, with WASM only for compute

- Good, because each screen is an ordinary web frontend, and the session stays in the shell.
- Bad, because a shared visual change touches more than one build once a second frontend exists.

### Webpack or Rspack module federation

- Good, because a remote bundle can be loaded without rebuilding the shell.
- Bad, because one bundler runtime and its shared-library contract would become the composition mechanism before a second screen exists.

### Each area as its own site and its own sign-in

- Good, because each area could be opened on its own origin.
- Bad, because the session and the spool would have to be stitched back together.

## More Information

This amends the screen clauses of [ADR 0001](0001-runtime-baseline.md) and [ADR 0003](0003-compile-time-crates.md). The server remains one Rust process. Filament remains a library crate in that process. A frontend route does not give filament its own database or its own site on day one.

## Amendments

None.
