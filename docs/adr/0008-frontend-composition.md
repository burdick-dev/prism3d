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
- Every screen loaded by module federation
- Route-mounted workshop and filament screens, with the slicer as a module-federation remote
- Each area as its own site and its own sign-in

## Decision Outcome

Chosen option: "Route-mounted workshop and filament screens, with the slicer as a module-federation remote", because the ordinary screens share a shell and the slicer is the one surface large enough to ship on its own.

A shell on one origin owns the OIDC session and the routes. The workshop screen, and later filament, are frontends mounted by route. The slicer is a module-federation remote loaded by that shell. A frontend calls the Rust API. It does not hold a printer connection, a database, or its own sign-in.

The frontends are served with the one Prism3D deployment. A later frontend may be built and versioned on its own, and still be mounted on this origin. It does not become a second service.

WebAssembly is the slicer engine, loaded in a worker inside the slicer remote. It is not the page, and it is not a second remote.

The slicer does not share printer state with the shell. When a slice is finished, it hands the file to the service. [ADR 0009](0009-sliced-file-event.md) records that handoff.

The UI framework is chosen against the workshop screen. This decision does not name one.

### Consequences

- Good, because a filament screen can ship without recompiling the printer screen, and without a second copy of the spool.
- Good, because the slicer bundle can change without rebuilding the workshop screen.
- Bad, because the frontends do not share Rust types with the server.
- Bad, because the shell and the slicer remote share a federation contract, and day one still draws that shell around a single screen.

### Confirmation

Review rejects a workshop page compiled to WASM, module federation for the workshop or filament screens, an iframe composition, a second sign-in, or a frontend that opens its own printer connection. The slicer remote is the exception to the federation rejection.

## Pros and Cons of the Options

### One Rust screen compiled to WASM

- Good, because the screen and the server could share types.
- Bad, because the printer page would pay for a toolchain that only the slicer needs.

### Every screen loaded by module federation

- Good, because any screen could ship without rebuilding the shell.
- Bad, because the workshop and filament screens would take on a bundler contract they do not need.

### Route-mounted workshop and filament screens, with the slicer as a module-federation remote

- Good, because the ordinary screens stay routes, and the slicer can still ship as its own bundle.
- Bad, because a shared visual change touches more than one build once a second frontend exists.

### Each area as its own site and its own sign-in

- Good, because each area could be opened on its own origin.
- Bad, because the session and the spool would have to be stitched back together.

## More Information

This amends the screen clauses of [ADR 0001](0001-runtime-baseline.md) and [ADR 0003](0003-compile-time-crates.md). The server remains one Rust process. Filament remains a library crate in that process. A frontend route does not give filament its own database or its own site on day one.

## Amendments

None.
