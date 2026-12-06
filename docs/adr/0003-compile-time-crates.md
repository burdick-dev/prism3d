# Compose the app from crates, not federated sites

- Status: accepted
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How should filament, and later the slicer, stay separate without becoming a second application on day one?

## Decision Drivers

- A spool updated by an AMS and a spool opened from a label are the same row.
- The screen is Rust compiled to WASM.
- Filament does not need its own site on day one.
- A later slicer is a C++ engine compiled to WASM, not a JavaScript bundle.

## Considered Options

- One Cargo workspace, library crates, one server, and one WASM screen
- Module federation, with filament as a runtime JavaScript remote
- A separate filament webapp on day one
- A runtime plugin loader

## Decision Outcome

Chosen option: "One Cargo workspace, library crates, one server, and one WASM screen", because the boundaries are compile-time and the spool stays in one database.

Filament is a library crate and a route in that screen. Each printer protocol is a library crate behind the one connection owner. Nothing is loaded into the process after it starts.

### Consequences

- Good, because filament can later grow a standalone binary from the same crate without a rewrite.
- Good, because a new protocol is a new crate and a new build, not a plugin format.
- Bad, because filament cannot be deployed or versioned apart from the app on day one.
- Bad, because the slicer, when it exists, joins by a crate or a WASM worker boundary rather than by module federation.

### Confirmation

Review rejects a second frontend deployment, a JavaScript module-federation host, or a runtime plugin loader as part of the day-one app.

## Pros and Cons of the Options

### One Cargo workspace, library crates, one server, and one WASM screen

- Good, because the AMS update and the filament screen share one spool.
- Bad, because a change to filament ships with the whole app.

### Module federation, with filament as a runtime JavaScript remote

- Good, because a JavaScript host can load a remote UI after startup.
- Bad, because this screen is WASM, and federation would add a JavaScript shell to compose it.

### A separate filament webapp on day one

- Good, because filament could be opened on its own origin.
- Bad, because the session, the routing, and the finished-print update would have to be stitched back together.

### A runtime plugin loader

- Good, because a protocol could be added without rebuilding.
- Bad, because no day-one boundary needs a crate loaded after the process starts.

## More Information

A direct route may open the filament screens. That route is still the same app.

The slicer is not part of this decision's implementation. When it is added, a model goes in and a sliced file comes out. The server stores the result.

## Amendments

~~None.~~

### Amendment 1

- Date: 2026-12-06

These sentences are struck:

~~The screen is Rust compiled to WASM.~~

~~One Cargo workspace, library crates, one server, and one WASM screen~~

~~Filament is a library crate and a route in that screen.~~

~~Bad, because the slicer, when it exists, joins by a crate or a WASM worker boundary rather than by module federation.~~

~~Review rejects a second frontend deployment, a JavaScript module-federation host, or a runtime plugin loader as part of the day-one app.~~

The Cargo workspace, the filament library crate, and the one connection owner stay. The screen is no longer a WASM page, and a later frontend may be a separate build. [ADR 0008](0008-frontend-composition.md) records how those frontends are composed. A runtime plugin loader is still rejected. A second filament site on day one is still rejected. Module federation is not how the workshop or filament screens are composed. The slicer remote is the exception, and it is recorded in ADR 0008.
