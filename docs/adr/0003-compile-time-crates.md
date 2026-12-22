# Build the services from crates, and load no plugins at runtime

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How should filament, and later the slicer, stay separate on the server without becoming a second application on day one? How is the repository laid out so that each app's boundary can be seen and checked? How the screens are put together is [ADR 0008](0008-frontend-composition.md)'s decision.

## Decision Drivers

- A spool updated by an AMS and a spool opened from a label are the same row.
- Filament does not need its own site on day one.
- A later slicer is a C++ engine compiled to WASM, not a JavaScript bundle.
- Apps are built and tested independently ([ADR 0010](0010-running-services.md)), but a change to what one app offers another must be made together with its callers. Whether a frontend app is versioned or released on its own is not decided.

## Considered Options

- One Cargo workspace, library crates, and one connection owner
- Module federation for the services, with filament as a runtime JavaScript remote
- A separate filament webapp on day one
- A runtime plugin loader
- A repository for each app

## Decision Outcome

Chosen option: "One Cargo workspace, library crates, and one connection owner", because the boundaries are compile-time and the spool stays in one database.

Printer protocols are library crates in the printer service, behind the one connection owner. The filament service owns the spool. Nothing is loaded into a process after it starts, and a runtime plugin loader is rejected.

[ADR 0008](0008-frontend-composition.md) records the frontends, and [ADR 0010](0010-running-services.md) records the services, the apps and the host. The filament app is not a second origin. How one app's screens are loaded into a page composes screens, not services, and does not change how the services are built. That mechanism is not chosen; [#549](https://github.com/burdick-dev/prism3d/issues/549) decides it.

### One repository, laid out by app

Prism3D stays one repository:

- A contract change lands with its callers in one pull request.
- Shared code needs no published packages.
- Linting, formatting, tests and CI are configured once, and each app still gets its own test suite and CI target ([#560](https://github.com/burdick-dev/prism3d/issues/560)).

Isolation between apps comes from build checks, not from separate repositories.

Some things may live elsewhere: the filament catalog, which is already separate ([ADR 0018](0018-published-filament-catalog.md)), the browser extension ([ADR 0024](0024-model-connectors.md)), a desktop helper, and the manifests a Home Assistant app repository needs.

The folders mirror the app map in [ADR 0010](0010-running-services.md), so a boundary is visible in the tree:

```
apps/
  printers/     service/   web/
  filament/     service/   web/
  projects/     service/   web/
  production/   service/   web/
  settings/                web/
host/           service/   web/      sign-in, configuration, the shell
shared/                              code more than one app uses
```

- An app's server code and web code sit together under its folder. Settings has screens only.
- `host/` is the piece every release includes.
- `shared/` holds what more than one app uses: the web runtime, design tokens, contract definitions and their stand-ins, the filament rules library, and test helpers.
- Nothing under one app's folder is imported by another app. Code two apps need moves to `shared/`, or is reached through a contract.
- `apps/production/service/` is the target folder for Production's server code. The folder does not decide whether that code is a crate, a program or a service of its own. That is open ([ADR 0010](0010-running-services.md)).

The [code-structure guide](../development/code-structure.md#repository-layout) lists where each of today's crates and web folders goes, and the names of the Cargo and web workspace members. Each restructuring issue under [#564](https://github.com/burdick-dev/prism3d/issues/564) moves the code it touches into this layout. There is no separate move of everything at once.

### Consequences

- Good, because the filament service became its own program from the same crates without a rewrite ([ADR 0015](0015-filament-service-process.md)).
- Good, because a new protocol is a new crate and a new build, not a plugin format.
- Good, because each app's server and web code are found in one folder, and shared code is visibly separate.
- Bad, because today filament is built and released with the rest of the workspace, not versioned apart from it. That is current practice, not a rule of this record: apps are built and tested independently, and whether one is versioned or released on its own is not decided.
- Bad, because one repository does not keep apps apart by itself, so the import rule needs a check that fails the build.

### Confirmation

Review rejects a runtime plugin loader, an import from one app's folder into another's, and a second repository for an app. Build checks enforce the import rule as each app moves into the layout. Until an app has its check, review enforces it.

## Pros and Cons of the Options

### One Cargo workspace, library crates, and one connection owner

- Good, because the AMS update and the filament screen share one spool.
- Bad, because a change to filament ships with the whole app.

### Module federation for the services, with filament as a runtime JavaScript remote

- Good, because a JavaScript host can load a remote UI after startup.
- Bad, because it composes screens, not services: the spool, its rows and the AMS update still need one owner on the server. For screens it is one candidate, not a requirement ([ADR 0008](0008-frontend-composition.md)).

### A separate filament webapp on day one

- Good, because filament could be opened on its own origin.
- Bad, because the session, the routing, and the finished-print update would have to be stitched back together.

### A runtime plugin loader

- Good, because a protocol could be added without rebuilding.
- Bad, because no day-one boundary needs a crate loaded after the process starts.

### A repository for each app

- Good, because nothing could import across apps by accident.
- Bad, because a contract change would need a pull request in each repository, shared code would need published packages, and the tooling would be configured once for each.

## More Information

A direct route may open the filament screens. That route is still the same app.

The slicer is not part of this decision's implementation. When it is added, a model goes in and a sliced file comes out. The server stores the result.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
