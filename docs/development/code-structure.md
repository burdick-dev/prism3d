# Code structure

These are the rules reviewers apply to how code is laid out. Linters and CI enforce the limits that can be measured. The rest is judged in review, before style comments, against the reasons below.

## Limits

CI fails when a limit is passed. Do not raise a limit to fit a change. Split the code instead.

| What | Limit | Enforced by |
| --- | --- | --- |
| Rust function | 80 lines, cognitive complexity 20, nesting depth 4, 6 arguments | Clippy, through `clippy.toml` and `[workspace.lints]` |
| Rust source file | 400 lines | `scripts/size-budget.sh` |
| Web function or component | 80 lines, cognitive complexity 15 | Biome, through `biome.json` |
| Web TypeScript file | 250 lines | `scripts/size-budget.sh` |
| Web CSS file | 300 lines | `scripts/size-budget.sh` |

Files already over a limit are listed in `scripts/size-budget.txt` and may only shrink. Tests are exempt from the file limit, but not from the function limit.

An exemption is written where it applies, with its reason and the change that removes it. Examples are a `biome-ignore` with a reason, or an `overrides` entry in `biome.json`. An exemption with no reason is rejected in review.

## Repository layout

Prism3D is one repository, and its folders mirror the app map ([ADR 0003](../adr/0003-compile-time-crates.md#one-repository-laid-out-by-app), [ADR 0010](../adr/0010-running-services.md)):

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
- `e2e/`, `scripts/`, `docker/` and `docs/` stay at the root. `e2e/` covers what crosses apps.

The code is not in this layout yet. Each restructuring issue under [#564](https://github.com/burdick-dev/prism3d/issues/564) moves the code it touches, and updates the size budget, coverage paths and CI job selection that name the old paths. There is no separate move of everything at once. The sections below this one describe the code where it is today.

### Where today's crates go

| Today | Goes to | Cargo member |
| --- | --- | --- |
| `crates/prism3d`: `printers`, `prusa`, `jpeg`, and the printer power bindings in `home_assistant` | `apps/printers/service` | `printer-service` |
| `crates/prism3d`: `app`, `pages` | `host/service` | `prism3d-host` |
| `crates/home-assistant` | `host/service` | part of `prism3d-host` |
| `crates/prism3d`: `production` | `apps/production/service` | Not decided |
| `crates/identity` | `host/service` | part of `prism3d-host` |
| `crates/ai` | `host/service` | part of `prism3d-host` |
| `crates/filament-service` | `apps/filament/service` | `filament-service` |
| `crates/filament` | `shared/filament` | `filament` |
| `crates/project-service`, without the plate-preparation code [#568](https://github.com/burdick-dev/prism3d/issues/568) identifies | `apps/projects/service` | `project-service` |
| `crates/project-service`: that plate-preparation code | `apps/production/service` | Not decided |
| `crates/test-support` | `shared/test-support` | `test-support` |
| What one service offers another, and the stand-ins tests use for it | `shared/contracts` | `prism3d-contracts` |

- `prism3d` stops being a program. It names the full release.
- Production's code goes to `apps/production/service` however it ends up running. Whether it is a crate, a program or a service of its own is not decided ([ADR 0010](../adr/0010-running-services.md)), so it has no member name yet.
- `designs` in `crates/project-service` is My Designs. It stays with the project service until its ownership is decided ([ADR 0023](../adr/0023-project-app.md#personal-work-is-not-project-membership)).
- What a service needs in order to trust the caller the host verified is a contract, so it moves from `crates/identity` to `shared/contracts`.

### Where today's web folders go

| Today | Goes to | Web member |
| --- | --- | --- |
| `web/src/workshop/` | `apps/printers/web` | `@prism3d/printers` |
| `web/src/filament/`, `web/filament/` | `apps/filament/web` | `@prism3d/filament` |
| `web/src/projects/`, `web/projects/` | `apps/projects/web` | `@prism3d/projects` |
| Production's screens, which [#572](https://github.com/burdick-dev/prism3d/issues/572) builds | `apps/production/web` | `@prism3d/production` |
| `web/src/settings/`: the page and the common sections | `apps/settings/web` | `@prism3d/settings` |
| `web/src/settings/`: a section one app contributes, such as `projects/` or `spoolman/` | that app's `web` folder | that app's member |
| `web/src/sign-in/`, `brand/`, `App.tsx`, `main.tsx`, `access.tsx`, the `shell*` and `sidebar-*` files | `host/web` | `@prism3d/host` |
| `tokens.css`, `styles.css`, `ui.tsx`, the dialog, picker, drop-zone and appearance files, and `web/src/__tests__/` helpers | `shared/web` | `@prism3d/shared` |

The My Designs screens (`web/src/projects/designs/`, `workspace.tsx`) move with the rest of `web/src/projects/` until their ownership is decided.

Moving code into this layout changes no screen, so it needs no Figma work. A change to the navigation or to what a screen shows goes to the Figma thread first ([which designs to use](../design/README.md#which-designs-to-use)).

A top-level file in `web/src` that this table does not name goes with the one app that uses it, or to `shared/web` when more than one does. The root `package.json` becomes the web workspace root. [#550](https://github.com/burdick-dev/prism3d/issues/550) sets the toolchain for these members.

## Server modules

The server is grouped by domain, and each module has one job.

| Module | Owns |
| --- | --- |
| `app` | Shared state, the router, and which routes need a session. No domain logic. |
| `error` | `ApiError`. A handler returns it instead of building a status, and every 500 is logged where it is created. |
| `pages` | The screens: the built web app, or a plain fallback page when it has not been built. |
| `prism3d_identity::sign_in` | The local host's passkeys, providers, login, profile grants and sign-in policy. Handlers use `prism3d_identity::Host`, never printer state. |
| `printers` | Printers: their protocol, their session, what they report, how they are stored, and their API. |
| `production` | Grouped plate requests, queue progress and job reservations. No printer connections, machine history writes or direct access to Projects storage. |

Inside `printers`:

- `protocol` lists the protocols. A new protocol is one `Protocol` variant, one module beside `moonraker`, and a migration that allows the new value. Handlers, the session, and the store do not change.
- `status` is what a printer reports, in terms that do not depend on its protocol. Protocol modules translate into these types. Nothing outside a protocol module sees a Moonraker object name.
- `session` owns a printer's connection. There is one task per printer, and only that task talks to the printer.
- `store` is the only code that reads or writes the `printers` table.
- `http` holds the handlers. They validate input, call `store` and `protocol`, and answer. They hold no SQL and no protocol details.

## Web screens

A screen gets a folder named for what it shows. The workshop screen is the example:

| Folder | Holds |
| --- | --- |
| `workshop/` | `screen.tsx`, which chooses the view and connects the hooks to the parts, and `workshop.tsx`, the printer list. |
| `workshop/data/` | Types, pure helpers, requests, and hooks: `use-printers` polls the list, `use-models` reads the models, `use-one-at-a-time` runs one write at a time, and `printer-api` turns each write into the outcome a person sees. Nothing here renders. |
| `workshop/card/` | The printer card and its sections, with their styles. |
| `workshop/forms/` | The add and edit forms, the model picker, and the printer types. |
| `workshop/dialogs/` | The remove and stop dialogs. |

The filament app is a second build from the same `web/src` ([ADR 0008](../adr/0008-frontend-composition.md)). Its page is `web/filament/index.html`, whose one-line `entry.ts` loads `filament/main.tsx`, because the dev server serves only that folder. `web/vite.filament.config.ts` builds it to `web/dist-filament`. It uses the shell, tokens and parts the workshop uses:

| Folder | Holds |
| --- | --- |
| `filament/` | `main.tsx`, the entry; `app.tsx`, which chooses the page from the address; and the parts every page uses: the section chips, the credit, links, swatches and the meter that shows what is left of a spool. |
| `filament/data/` | The catalog's and your spools' types and requests, how their values read, the page's address, and the hooks that load each page. Nothing here renders. |
| `filament/catalog/` | The catalog: search, filters and cards. |
| `filament/filament-page/` | A filament's page: its colors, print settings and sizes. |
| `filament/my-spools/` | My spools: your spools grouped by filament, their counts, search and filters, and the Used up view. |
| `filament/add-spool/` | Add a spool: the form for one catalog color, and what it sends. |
| `filament/import/` | Import spools: a Spoolman or 3D Filament Profiles export in four steps, File, Filaments, Places, and Check and import, with the choices kept between steps until Import. |
| `filament/spool-page/` | One spool, by the code on its label: its weight, where it is, what it cost and its history; updating its weight, editing it, its holder, moving it and finishing with it. |
| `filament/places/` | Places: storage with the boxes inside it, dryers, and each printer's AMS units and external holders with the spools in each; adding, editing, deleting and ordering places; and One place, My spools for one place. |

Across the web app, tests live in a `__tests__` folder beside the code they cover, such as `workshop/card/__tests__/` or `sign-in/__tests__/`. Helpers every test uses (the DOM setup, the fake API, and accessibility queries) sit in `web/src/__tests__/`. Tests of the whole screen live in `workshop/__tests__/`, one file for each thing a person does there: the list, adding, editing, and controls. Shared fixtures and fake-API helpers sit in the same `__tests__` folder; they are not tests themselves and do not count towards coverage.

A part's styles sit with the part and are imported by it. `styles.css` holds only what the whole app shares.

## What review rejects

- An import from one app's folder into another's. Move the code to `shared/`, or reach it through a contract.
- New code added outside the [repository layout](#repository-layout) when its app has already moved.
- A handler that runs SQL itself, or builds a protocol request.
- A protocol detail, such as a Moonraker object name or a Bambu field, outside that protocol's module.
- A module or component with two jobs. If describing what it owns needs "and" between unrelated things, it is two modules.
- A new `match` on the protocol outside `printers/protocol.rs`.
- A 500 returned without going through `ApiError`, which means it is not logged.
- A web screen component that fetches, polls, and renders. Data loading belongs in a hook or a request module, and the component renders.
- Copying a helper instead of moving it somewhere both callers can use it.

## Why

These rules keep each part replaceable on its own. A second protocol should not touch sign-in. A settings section should not touch the workshop screen. The service should stay easy to read when there are many printers and many screens. The aim is the same as SOLID's single responsibility and CUPID's domain-based, composable properties, applied to this code rather than as general slogans.
