# Give each data-owning app its own database, and migrate it with SQLx

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How should Prism3D store its workshop records, how are they split between apps, and how should each schema change?

## Decision Drivers

- An AMS update and the spool screen must share one row.
- A migration that has shipped must not be rewritten.
- Helm and Docker Compose must run the same process.
- The integration test must run the same SQL as startup.
- A dryer is a place, not a second inventory.
- Each app runs on SQLite or Postgres ([ADR 0001](0001-runtime-baseline.md)), and bundled or alone.
- An app restored from an older backup must not break the others.

## Considered Options

- SQLx migrations: ordered SQL files, applied by the server before it listens
- Flyway, as a separate migration command or container
- An ORM that generates and rewrites the schema

## Decision Outcome

Chosen option: "SQLx migrations: ordered SQL files, applied by the server before it listens", because it is versioned SQL with a history and checksums, and it does not add a second runtime.

**One database per data owner.** Each [backend data owner](0010-running-services.md#storage-and-events) is the only writer of its rows. Settings owns no database.

The rule and execution owner for [Automations](0010-running-services.md#user-defined-automations) is settled under #587; it follows these ownership and migration rules.

- The host owns profiles, sign-in, grants and shared configuration.
- [Storage](0029-managed-storage.md) owns the location registry, encrypted storage credentials, object references and quota accounting. It does not own another module's schema or business records.
- [Observations](0013-sampled-readings.md) owns one time-series database per installation. Only it migrates measurement history, regardless of how many apps use it.
- [Machines](0010-running-services.md#machines-and-capabilities) owns equipment identity, capabilities, observed jobs and job events.
- Filament owns places, spools, drying entries and detector progress.
- Projects owns logical files, revisions, manifests and their bindings to stored content.
- Production owns plate requests, the queue, job reservations and dispatch instructions.

- There is no shared schema. No foreign key, join, query or migration names another app's table. A link to another app's record is stored as its id, and an app tolerates an id whose record the other app no longer has.
- What an app needs from another comes through that app's published contract ([ADR 0021](0021-public-filament-api.md)), and events between them travel as [ADR 0010](0010-running-services.md#events-between-apps) records.
- An app's database is the same bundled or standalone, and it has one migration path. There is no bundle-only step.

**Migrations.** Each app keeps one ordered migration history. It applies its own pending migrations before it accepts connections, and refuses to start if one fails. Its database records only its own history. Migrations stay SQLx's ordered SQL files. Once an app runs on SQLite, it keeps one set of files for Postgres and one for SQLite, under the same versions, and every later step is written in both. Before its SQLite port an app keeps Postgres files only. Tests apply an app's migrations to a disposable database of each kind it supports ([ADR 0005](0005-testing-trophy.md)). A migration is a reviewed SQL file in the repository, not a schema diffed from Rust structs.

Nothing before Milestone 1 needs an upgrade path ([#533](https://github.com/burdick-dev/prism3d/issues/533)), so each app's history is squashed into a fresh baseline: on Postgres when the app gets its own database, and on SQLite when it is ported. Apart from those squashes, a shipped migration file is never edited: a change is a new file.

### Order of work

#534 selects ownership, contracts and the query approach. #535 defines contract shapes and authorization while #536 prepares the dual-database harness. In the server lane, #566 extracts the host and #568 removes Projects' plate-preparation implementation; #569 implements Production behind its own contract. #537 and #538 replace cross-owner database access. These steps may run concurrently only where their explicit blockers permit.

After boundaries are explicit, #539 gives Machines, Filament and Projects distinct Postgres databases and fresh baselines. Host and Production receive their own databases when extracted, through #626 and #627. #540 replaces Postgres `NOTIFY` inside an owner with bounded in-process browser notifications; #590 routes cross-owner native notices while durable catch-up remains an owner-contract read. #546 converts the Postgres queries using the selected builder before SQLite ports. Port Filament (#541), Projects (#542) and Machines (#543); separately port Host (#626) and Production (#627). New owners Observations (#613) and Storage (#616) begin with SQLite and Postgres support. #544 packages SQLite defaults only after all owners included in a release have passing database tests. Preserve #622 as the external snapshot handoff; it does not depend on or implement a backup service.

### Query library

Select **SeaQuery 1.0 over SQLx 0.9** (`sea-query-sqlx` 0.9) for #546. Crates.io metadata confirms the adapter supports this workspace's SQLx 0.9.1 and Postgres/SQLite backends. One query definition targets both databases while SQLx keeps pools, transactions, row types and the migration runner. The ADR remains `proposed` under the [status policy](README.md#proposed-until-milestone-1).

- **JSON:** values bind on both databases. The operators differ (`jsonb` and `->>` on Postgres, `json_extract` on SQLite), so an app keeps them in its one named place for database-specific expressions, as #546 requires.
- **Upserts and returned rows:** `ON CONFLICT` and `RETURNING` are expressed once. SQLite has had `RETURNING` since 3.35.
- **Dates and times:** chrono values bind on both, but SQLite stores them as text. Every stored time is UTC in one fixed format, so text order is time order. #541 checks this on each table it ports.
- **Migrations:** stay SQL files for each database, as above. SeaQuery's schema statements are not used for migrations, so a migration remains a reviewed file.

Options weighed:

- **SeaQuery over SQLx (selected for #546).** Good, because it keeps SQLx, reviewed migrations and existing integration tests while converting one query at a time. Bad, because query-builder code is longer than SQL, and any database-specific operation remains explicit in its app's named place.
- **SeaORM.** Good, because it is built on SeaQuery and SQLx 0.9, and adds entities and relations. Bad, because entity models and active records are a second model of every table beside the store modules, and its migration tool would compete with reviewed SQL files.
- **Diesel.** Good, because queries are checked against the schema at compile time. Bad, because it replaces SQLx with its own connections and migrations, needs a separate crate to run async, and code shared across two backends needs a connection that can be either. That means rewriting the data layer, the migrations and the test harness at once.
- **Hand-written SQL that both databases accept.** Good, because it adds nothing. Bad, because `jsonb`, upserts and date functions differ, so about 280 call sites would each need two versions or a lowest-common-denominator query.

### Records

Identifiers are UUIDs. A place is one table, and its kind distinguishes a shelf, a cabinet, a dryer, an AMS, an external holder, and a used-up bin. A printer is not a spool's place ([ADR 0019](0019-physical-places.md)). A drying entry records when, how hot, how long, and which spools were in that place. Moving a spool there changes its place and does not by itself record drying.

A spool stores its price, seller, place, and remaining weight. It also stores its own copy of what the published filament catalog has for its color, filament, brand and size, as JSON with a schema number, and the values edited on it ([ADR 0018](0018-published-filament-catalog.md)). A linked spool points at a color of that catalog with the product revision it is; a custom spool has no link. There are no separate own filaments. The catalog's color ids are the merged catalog's ([ADR 0016](0016-merged-filament-catalog.md)), and an id never stops resolving. The catalog is not stored in the database, so the filament service fills and updates linked spools' copies from the catalog it loads when it starts, not in a migration. A spool saved earlier from a color that the loaded catalog lacks, such as one only SpoolmanDB had, keeps its link, shows with no catalog color while it has no copy, and gets its copy from the first catalog that has the color. The catalog snapshot is not part of this schema.

A job keeps started, paused, resumed, stopped, failed, finished, and filament-used as event rows. Stopped is a job a person cancelled. Failed is one the printer ended on an error. A job also keeps its name, the printer's own id for it when the printer gives one, when it started and ended, and the printer's name. Removing a printer neither deletes its jobs nor is refused because of them: the jobs stay, unlinked from the printer, and keep its name (#7). A printer row is the workshop's record of a machine. Raw protocol payloads are not stored as the history.

### Consequences

- Good, because Helm and Compose do not need a separate migration job.
- Good, because a bad statement fails in the same way in tests and at startup.
- Bad, because a correction to a shipped migration requires a new migration instead of an edit.
- Good, because an app's tables can be backed up, restored and moved alone, and a standalone app joins a bundle with its database as it is.
- Bad, because once an app is ported, every migration step is kept for two databases.
- Bad, because a view that combines two apps' records, such as a spool's prints, is assembled through contracts, not by a join.

### Confirmation

Review rejects Flyway or a second migration runner, an edited migration that has already shipped (apart from the baseline squashes above), a dryer table that is not a place, a mock in place of a disposable database, and a schema that stores raw printer or Home Assistant payloads as the workshop history. Review also rejects a foreign key, join, query or migration that names another app's table, a migration that runs only when bundled, and, in an app already ported to SQLite, a migration step written for only one of the two databases.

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

The first migrations are the workshop-records issue. This decision does not choose a hosting provider for Postgres. An app given Postgres takes a connection string from its package. [Order of work](#order-of-work) lists the issues that separate the databases and bring each app to SQLite. The library versions above were checked on crates.io when this was written: `sea-query` 1.0.2, `sea-query-sqlx` 0.9.1 (requires `sqlx` ^0.9), `sea-orm` 2.0.4 (requires `sqlx` ^0.9.0) and `diesel` 2.4.1.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

**[#539](https://github.com/burdick-dev/prism3d/issues/539):**
~~After boundaries are explicit, #539 gives Machines, Filament and Projects distinct Postgres databases and fresh baselines. Host and Production receive their own databases when extracted, through #626 and #627.~~
The fresh PostgreSQL layout in #539 covers Host, Machines and Filament and
keeps the separate Projects and opt-in Production databases. All five use one
SQLx baseline per owner, not per release, with SQLx's default history table in
each database. Settings owns none; Storage and Observations use their own
settings when registered, not provisioned early. #626 and #627 are still the
SQLite ports. No migration or startup path copies or uses earlier alpha
databases.
