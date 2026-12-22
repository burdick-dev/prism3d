# Run the workshop as separate services

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

Which programs run, which areas are apps, and which responsibilities stay inside one of them?

The lines were first drawn as three services and three web apps, and they did not follow the products. The `prism3d` server was the host (sign-in, Settings, pages) and the printer service at once, and it also held the print queue. Projects held a file library, discovery and plate preparation in one.

## Decision Drivers

- One owner must hold each printer connection.
- The spool has one writer, and the phone and the AMS both change it.
- A person may want only printers, only filament or only projects. Each must be useful without the others.
- The slicer, CAD and the print queue need files and printers, and are not useful without both.
- Sign-in, shared configuration and the shell are needed by every release, so they cannot belong to one app.
- Notifications and power settings are configuration, not programs.
- Helm and Compose must describe the same set.

## Considered Options

- One process for the whole workshop
- A process per PrintBuddy module
- The services listed below, with no process for settings, notifications, or power

## Decision Outcome

Chosen option: "The services listed below, with no process for settings, notifications, or power", because the boundaries match the writers, the runtimes and the products, and the rest is configuration.

### The rule

- A **backend service** is a program that is useful running alone and owns its data.
- A **frontend app** is an area of screens that can be built and tested alone ([ADR 0008](0008-frontend-composition.md)). It can be finer than a service. An app does not need a backend service of its own.
- A **release** is the host plus a chosen set of apps ([ADR 0006](0006-helm-and-compose.md)).

### The apps

| App | Runs alone | Holds | Needs |
|---|---|---|---|
| Printers | Yes | Monitoring, control, cameras, history | Nothing |
| Filament | Yes | Spools, places, drying, catalog | Nothing |
| Projects | Yes | Files with revisions and origin, projects that tie a model's files together from CAD source to sliced file, discovery and import | Nothing |
| Production | No | The slicer, CAD, production across printers and plates, and the job queue | Projects for files and Printers to send to. Filament when present |
| Settings | With any release | The Settings screens | Nothing |

Settings is an app with screens only, and every release includes it. Each installed app contributes its own sections. Settings is one way to change configuration. It is not where configuration lives: an app reads its configuration from the service that stores it ([ADR 0011](0011-settings.md)) and works when the Settings screens are absent.

### The host

The host supplies sign-in, shared configuration and the shell. It owns the configuration and connections that more than one app uses. Each service still stores the configuration it acts on ([ADR 0011](0011-settings.md)). The host is part of every release, and it is not an app. It holds no printer state.

The host is split out of the `prism3d` server ([#566](https://github.com/burdick-dev/prism3d/issues/566)). After the split the printer service is a peer of the other services: it checks a caller the way they do, and it does not own sign-in, Settings or the pages.

### The services

The printer service backs Printers. It owns the sessions, the live status, the controls, cameras, history and the current job. It reports a tray it saw and the grams a job used. It reads Home Assistant plugs and printer sensors, and it sends notifications, from its own configuration. It is the only service that connects to a printer, and it runs as one replica. On its own it is worth running: it watches every printer in one place while desktop slicers send the jobs ([ADR 0001](0001-runtime-baseline.md)).

The filament service backs Filament. It owns places, spools, and drying entries, and is the only writer of those rows. It applies a tray observation or a filament-used event. The phone files a spool and records drying through this service ([ADR 0015](0015-filament-service-process.md), [ADR 0022](0022-filament-product.md)).

The `project-service` backs Projects. It owns the stored files and their revisions, and the model-site connectors ([ADR 0023](0023-project-app.md), [ADR 0024](0024-model-connectors.md)). It owns the bytes and the access checks for both revisions and standalone artifacts. It holds no plate preparation, slicer or CAD code ([#568](https://github.com/burdick-dev/prism3d/issues/568)). It holds My Designs, each person's private work list, today. Whether that list stays with Projects or moves is not decided ([ADR 0023](0023-project-app.md#personal-work-is-not-project-membership)), so its placement and access rules stay as they are.

Production owns production and dispatch state: plate requests, the queue and job reservations. The slicer and CAD arrive inside it. It reads and saves files only through Projects, and it sends a job only by asking the printer service. It holds no printer connection. It uses Filament, when present, to match and reserve spools. It is offered only when Projects and Printers are both installed, so it exists only in the full bundle.

What is decided is what Production owns and where its code goes: `apps/production/` ([ADR 0003](0003-compile-time-crates.md)). Its server code sits today in the `prism3d` server (the queue, plate requests and job reservations), with any plate-preparation code in the `project-service`.

How Production runs is not decided. It may be a backend service of its own, or part of another program. Nothing here requires a separate process, a separate crate or an interim step towards one. [#569](https://github.com/burdick-dev/prism3d/issues/569) is where that boundary is worked out. Its title, "Make Production its own service", assumes the answer, so its scope needs correcting before it starts.

A confirmed print request, not a slice or an upload, supplies the durable instruction and the service-resolved storage reference [described in ADR 0009](0009-sliced-file-event.md#dispatch-requires-confirmation). Only the printer service talks to the printer. Projects works without Production and without the printer service.

No app's service needs another app's service in order to start. What an app uses from another app is absent, not broken, when that app is not installed, and returns when it is.

### Storage and events

The ingress serves one origin. Each service owns its data, and no service reads or writes another's.

How that data is stored, and how events travel between services, is being redrawn under [#533](https://github.com/burdick-dev/prism3d/issues/533): one database for each data-owning backend, SQLite by default and PostgreSQL by opt-in. Settings has screens only and owns no database. Whether Production has a database of its own follows from how it runs, which is open. [#534](https://github.com/burdick-dev/prism3d/issues/534) edits this section once that is decided. Until then it describes what runs today: Postgres is one server, the event log is in that same server, and there is no message broker. An event bus is among the options #534 weighs.

Object storage is any S3-compatible store, and RustFS is the recommended one. The default Compose workshop includes a private RustFS bucket for Projects. The bucket has no published port and is not a startup requirement for Workbench or Discover.

### What is not a process

Settings, notification delivery, and power readings are not processes. Sign-in is part of the host ([ADR 0004](0004-oidc-sign-in.md)), and an identity provider a deployment configures is not a process this repository runs. Obico stays an external service.

### Consequences

- Good, because a filament change does not restart the printer sessions.
- Good, because Printers, Filament and Projects each install and run alone.
- Good, because a release that includes Printers but not Production still records a desktop-started print.
- Bad, because the spool tables created with the printer service now belong to the filament service, and the shipped migration is not edited to move them.
- Bad, because a start from Production crosses Production, Projects and the printer service.
- Bad, because the host is one more piece, and every release must include it.

### Confirmation

Review rejects a second process that opens a printer connection, a notify or power or settings process, a message broker added ahead of [#534](https://github.com/burdick-dev/prism3d/issues/534)'s decision, and a second writer of the spool.

Review also rejects sign-in, Settings or shell code in the printer service, printer state in the host, plate preparation, slicer or CAD code in the `project-service`, a service that will not start without another app's service, and Production reaching Projects or Printers by anything other than what they publish to other apps.

## Pros and Cons of the Options

### One process for the whole workshop

- Good, because one deployable is smaller to operate.
- Bad, because the slicer runtime, the spool writer, and the printer session would restart together.
- Bad, because nobody could install only one part.

### A process per PrintBuddy module

- Good, because every feature could be deployed alone.
- Bad, because cameras, archives, finance, and the virtual printer would become services before they are a product.

### The services listed below, with no process for settings, notifications, or power

- Good, because each process matches a writer, a runtime or a product.
- Bad, because Helm and Compose list more than one program.

## More Information

[ADR 0008](0008-frontend-composition.md) records the frontends. [ADR 0011](0011-settings.md) records where configuration lives. [ADR 0003](0003-compile-time-crates.md) records the repository and its folders. This decision does not add the chart or the Compose file.

[#564](https://github.com/burdick-dev/prism3d/issues/564) tracks making the code follow these boundaries.

Some issue text is ahead of this record and needs reconciling with it. #564, [#565](https://github.com/burdick-dev/prism3d/issues/565) and #569 describe Production as its own service, and a note on #533 gives the host and Production a database each. This record leaves Production's process and database open, and does not adopt that wording.

## Amendments

While this record is proposed, edit the sections above in place ([Proposed until Milestone 1](README.md#proposed-until-milestone-1)). Once it is accepted, this section is append only and the sections above are not edited. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
