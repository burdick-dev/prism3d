# Give Observations one workshop time-series database per installation

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

The printer history view (#89) graphs a reading and its target over a chosen range. Filament needs storage climate and dryer power readings. Automations may use the same measurements. How can these apps share readings without each collecting, storing and pruning its own copy?

## Decision Drivers

- Graphs must cover their longest range and survive a restart. They need a few hundred points, not every poll.
- A detector may need a brief outage or a change that would disappear when averaging points for a graph.
- Workshop history must work with [OpenTelemetry export](0001-runtime-baseline.md#operational-telemetry) disabled or unavailable.
- An installation should need neither a time-series store per app nor a separate server to operate.

## Considered Options

- One in-process Observations module with its own database
- A shared library with a time-series store in each app
- A dedicated time-series server or external observability backend

## Decision Outcome

Register **Observations** once per installation. It is a [Rust backend module](0010-running-services.md#the-services), not a frontend app, standalone product, broker or observability platform. It alone reads, writes, migrates and prunes one time-series database, SQLite by default or Postgres by opt-in under [ADR 0007](0007-schema-migrations.md). Sharing the capability does not mean sharing tables or connections.

### Recording and reading observations

- Machines and [device providers](0011-settings.md#device-providers) submit normalized measurements through a versioned in-process contract. They keep their connections. Observations never polls a printer or controls a device.
- Identify a series by stable source, source generation, device and capability or channel, not its display label. Preserve observation time, unit, quality and availability. Keep a target distinct from a measured value. Do not store raw protocol payloads.
- Store a reading once even if several apps use it. The consuming module owns the binding, including its revision and effective interval. Rebinding a dryer must not attribute the old meter's readings to its replacement.
- The contract offers the latest reading with freshness, time ranges, summaries and ordered catch-up. Restrict reads and change notices to authorized resources and intervals. A series ID is not permission to read it.
- Announce committed changes through [native notifications](0010-running-services.md#events-between-apps). A missed notice is recoverable from the owner. Unavailable is not zero, and a stale reading is not evidence that a machine is ready.

### Graphs and retention

Observations owns sampling, aggregation, downsampling and retention by series. Choose an interval fine enough for the shortest view and keep history at least as long as the longest supported range. Prune older graph samples. Keep one point per interval for a connected printer, whether printing or idle. Do not invent values while disconnected. Break the line at outages and gaps longer than a few intervals.

The printer history API stays with Machines. It checks access and requests the relevant series and time range from Observations. Preserve the card's heater keys (toolhead label, `nozzle`, `bed`, `chamber`) and fan keys (`fan:` plus label). The current value is the newest sample, with its age. Compute average, minimum and maximum from all valid samples in the range before reducing points for display.

A job keeps its events, not a second copy of the series. Machines uses the job's start and end to query history. Removing a printer clears its own samples without deleting its jobs or another resource's history from a shared meter.

### Inputs to automations

Graph samples are not a recovery log. When an automation needs finer detail, Observations preserves the ordered inputs it needs, including outages, with stable identities and a bounded recovery window. Downsampling or clearing a graph must not silently discard pending inputs. If required inputs are no longer available, report a gap rather than reconstructing them from averages.

For example, [Filament](0028-drying-sessions.md) reads dryer power changes and outages, not graph points. It commits its detector state, cursor, sessions and spool participation in its own database. Pruning the readings later does not remove those records. Observations neither interprets a drying cycle nor owns any resulting business action.

### Consequences

- One measurement can serve several authorized views and rules without several ingestion pipelines.
- Observations adds one database to back up. A failure affects all dependent histories. Surface missing coverage and reconcile after recovery; do not fall back to an app-local history or an external telemetry store.
- A spike shorter than a graph interval may not appear on the graph.

### Confirmation

- Test on SQLite and Postgres, bundled and standalone, with no collector. Prove two consumers can use one series without duplicating it or exposing unauthorized history.
- Check sampling intervals, gaps, targets, summaries before downsampling, retention, printer removal and meter rebinding.
- Interrupt delivery during a drying cycle. Replay from the committed cursor and check that an outage survives graph aggregation, the session is recorded once and expired inputs require review.
- Reject per-app time-series databases, cross-module queries, unbounded raw polls and workshop features that read from an observability backend.

## Pros and Cons of the Options

### One Observations module

One owner can enforce consistent quality, access and retention rules across sources. Consumers must agree on a contract that covers both graph resolution and recovery needs.

### Shared library with storage in each app

This shares code but still duplicates storage, migrations and pruning. Two consumers of the same meter could retain different accounts of an outage.

### Dedicated server or external observability backend

A specialized server offers time-series queries but adds infrastructure to every installation. An operator's monitoring system is optional and may drop or expire data independently of workshop needs. Neither is required for workshop history.

## More Information

- [#89](https://github.com/burdick-dev/prism3d/issues/89) sets out the printer history view. [ADR 0020](0020-server-data-and-change-stream.md#the-workshops-stream) describes its browser notifications.
- [ADR 0010](0010-running-services.md#when-an-app-is-absent-or-restored) covers recovery across module databases.

## Amendments

While this record is proposed, edit it in place. Once accepted, follow the [amendment rules](README.md#immutable-once-accepted).

None.
