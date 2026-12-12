# Build the services from crates, and load no plugins at runtime

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How should filament, and later the slicer, stay separate on the server without becoming a second application on day one? How the screens are put together is [ADR 0008](0008-frontend-composition.md)'s decision.

## Decision Drivers

- A spool updated by an AMS and a spool opened from a label are the same row.
- Filament does not need its own site on day one.
- A later slicer is a C++ engine compiled to WASM, not a JavaScript bundle.

## Considered Options

- One Cargo workspace, library crates, and one connection owner
- Module federation for the services, with filament as a runtime JavaScript remote
- A separate filament webapp on day one
- A runtime plugin loader

## Decision Outcome

Chosen option: "One Cargo workspace, library crates, and one connection owner", because the boundaries are compile-time and the spool stays in one database.

Printer protocols are library crates in the printer service, behind the one connection owner. The filament service owns the spool. Nothing is loaded into a process after it starts, and a runtime plugin loader is rejected.

[ADR 0008](0008-frontend-composition.md) records the frontends, and [ADR 0010](0010-running-services.md) records the processes. The filament app is not a second origin. Module federation loads the filament app, the slicer, and CAD into the shell; that composes screens, not services, and does not change how the services are built.

### Consequences

- Good, because the filament service became its own program from the same crates without a rewrite ([ADR 0015](0015-filament-service-process.md)).
- Good, because a new protocol is a new crate and a new build, not a plugin format.
- Bad, because filament is built and released with the rest of the workspace, not versioned apart from it.

### Confirmation

Review rejects a runtime plugin loader.

## Pros and Cons of the Options

### One Cargo workspace, library crates, and one connection owner

- Good, because the AMS update and the filament screen share one spool.
- Bad, because a change to filament ships with the whole app.

### Module federation for the services, with filament as a runtime JavaScript remote

- Good, because a JavaScript host can load a remote UI after startup.
- Bad, because it composes screens, not services: the spool, its rows and the AMS update still need one owner on the server. ADR 0008 uses it for the screens only.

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

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
