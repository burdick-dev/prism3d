# Keep one Postgres schema and migrate it with SQLx

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How should Prism3D store its workshop records, and how should that schema change?

## Decision Drivers

- An AMS update and the spool screen must share one row.
- A migration that has shipped must not be rewritten.
- Helm and Docker Compose must run the same process.
- The integration test must run the same SQL as startup.
- A dryer is a place, not a second inventory.

## Considered Options

- SQLx migrations: ordered SQL files, applied by the server before it listens
- Flyway, as a separate migration command or container
- An ORM that generates and rewrites the schema

## Decision Outcome

Chosen option: "SQLx migrations: ordered SQL files, applied by the server before it listens", because it is versioned SQL with a history and checksums, and it does not add a second runtime.

There is one Postgres server, not one database server per service. The printer service owns printers, jobs, and job events. The filament service owns places, spools, and drying entries, and it is the only writer of those rows. The shared event log lives in this same server.

A shipped migration file is never edited. A change is a new file. The migration that already created the spool tables is not rewritten, and later spool changes are new filament-service migrations. Each service applies its own pending migrations before it accepts connections, and it refuses to start if one fails. Tests apply a service's migrations to a disposable Postgres.

Identifiers are UUIDs. A place is one table, and its kind distinguishes a shelf, a cabinet, a dryer, an AMS, an external holder, and a used-up bin. A printer is not a spool's place ([ADR 0019](0019-physical-places.md)). A drying entry records when, how hot, how long, and which spools were in that place. Moving a spool there changes its place and does not by itself record drying.

A spool stores its price, seller, place, and remaining weight. It also stores its own copy of what the published filament catalog has for its color, filament, brand and size, as JSON with a schema number, and the values edited on it ([ADR 0018](0018-published-filament-catalog.md)). A linked spool points at a color of that catalog with the product revision it is; a custom spool has no link. There are no separate own filaments. The catalog's color ids are the merged catalog's ([ADR 0016](0016-merged-filament-catalog.md)), and an id never stops resolving. The catalog is not stored in the database, so the filament service fills and updates linked spools' copies from the catalog it loads when it starts, not in a migration. A spool saved earlier from a color that the loaded catalog lacks, such as one only SpoolmanDB had, keeps its link, shows with no catalog color while it has no copy, and gets its copy from the first catalog that has the color. The catalog snapshot is not part of this schema.

A job keeps started, paused, resumed, stopped, failed, finished, and filament-used as event rows. Stopped is a job a person cancelled. Failed is one the printer ended on an error. A job also keeps its name, the printer's own id for it when the printer gives one, when it started and ended, and the printer's name. Removing a printer neither deletes its jobs nor is refused because of them: the jobs stay, unlinked from the printer, and keep its name (#7). A printer row is the workshop's record of a machine. Raw protocol payloads are not stored as the history.

### Consequences

- Good, because Helm and Compose do not need a separate migration job.
- Good, because a bad statement fails in the same way in tests and at startup.
- Bad, because a correction to a shipped migration requires a new migration instead of an edit.

### Confirmation

Review rejects Flyway or a second migration runner, an edited migration that has already shipped, a dryer table that is not a place, a mock in place of the disposable Postgres, and a schema that stores raw printer or Home Assistant payloads as the workshop history.

## Pros and Cons of the Options

### SQLx migrations

- Good, because the SQL stays in the repository and runs inside the service.
- Bad, because SQLx is less widely known than Flyway.

### Flyway

- Good, because its versioned SQL and checksum history are proven.
- Bad, because it adds a JVM tool or an init container to a Rust service, and the tests must call that second runner.

### An ORM that generates and rewrites the schema

- Good, because the tables could be derived from Rust structs.
- Bad, because the generated schema can change without a reviewed SQL file, which hides the mistake the integration test is meant to catch.

## More Information

The first migrations are the workshop-records issue. This decision does not choose a hosting provider for Postgres. Compose and Helm both supply a connection string.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
