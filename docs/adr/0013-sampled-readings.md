# Give Observations one workshop time-series database per installation

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

The printer history view (#89) graphs a reading and its target over a chosen range. Filament needs storage climate and dryer power readings. Automations may use the same measurements. How can these apps share readings without each collecting, storing and pruning its own copy?

## Decision Drivers

- Operators choose what to capture and for how long. A printer sitting idle need not generate the same volume of data as one printing.
- Retained graph history must survive a restart. A graph needs a few hundred points, not every poll.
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

### Capture policy

All observation capture is configurable, including temporary buffers. Observations owns named capture profiles. An Admin can use a preset such as **Monitoring only**, **Standard**, **Diagnostics** or **Full archival**, or create a custom profile and assign it to several devices at once.

Resolve each setting in this order, stopping at the first explicit value: **series override → device override → assigned profile → workshop default**. An explicit **off** never means inherit. A device follows edits to its assigned profile without losing its overrides. [Settings](0011-settings.md#device-providers) shows the effective value and its source.

For example, twenty printers can share a profile that archives failed prints. If one printer has archiving explicitly off, changing the profile to archive all prints changes the other nineteen, not that printer.

- Choose which measurements to capture and when: on change, at a configured interval, at full fidelity or not at all. Select different policies for idle, preparation, active work, pauses, faults and cooldown. Full fidelity preserves every reading received for the selected series, not raw protocol payloads or a request to poll faster.
- Configure graph history, a bounded pre-event buffer and lossless session archives independently. For example, a printer can keep sparse idle samples, capture nozzle and bed temperatures throughout a print and retain no pre-print buffer. Another can show live status without recording history.
- Disabling capture stops new collection for that purpose, including during an active session. It neither erases existing history nor fills missed intervals when re-enabled. Record changes in coverage so a partial capture cannot appear complete.

### Graphs and retention

Configure resolution and retention by age for each series. Recent readings can stay at their captured resolution while older data is aggregated into progressively coarser intervals and eventually pruned. Preserve counts and extrema when combining intervals. Show the available resolution and gaps when a requested range exceeds the retained coverage. Never interpolate across an outage or a period with capture disabled.

Start with indexed samples for captured graph readings. In the [SQLite tier comparison](../development/observations-benchmark.md#sqlite-tier-comparison-2026-12-26), retaining 24 hours raw and compacting older dense minutes reduced the fleet database by 41% but more than doubled write time. It saved no rows on the idle and dryer workloads. Keep compaction off the default ingest path. The trial's 24-hour boundary is not a retention default. Budget separately for the WAL, maintenance and ordered recovery inputs.

The printer history API stays with Machines. It checks access and requests the relevant series and time range from Observations. Preserve the card's heater keys (toolhead label, `nozzle`, `bed`, `chamber`) and fan keys (`fan:` plus label). The current value is the newest sample, with its age. Compute average, minimum and maximum from all valid samples in the range before reducing points for display.

A job keeps its events, not a second copy of the series. Machines uses the job's start and end to query history. Removing a printer clears its own graph samples without deleting its jobs or another resource's history from a shared meter.

### Optional session archives

When enabled, Observations can retain a losslessly compressed capture linked to a print or drying session. Configure eligible sessions and outcomes, selected series, retention and storage limits separately from graph history. Preserve timestamps, units, source identity and gaps. A retained archive remains readable after graph downsampling. If a limit interrupts recording, surface incomplete coverage rather than silently reducing fidelity.

[Storage](0029-managed-storage.md) holds archive bytes at the selected location. Observations owns the session link, capture metadata and retention decision. It verifies the stored object before marking a capture complete and releases its reference when the archive expires. The time-series database remains local when using SQLite, even if archives go to a NAS or bucket.

Budget for a whole unpublished capture, not just the last chunk. In the [archive interruption trial](../development/observations-benchmark.md#archive-publication-after-writer-exit), all 431,048 print readings decoded before publication, and the staged files occupied as many bytes as the published archive. Independently decodable chunks limit the damage from a broken chunk, not the cost of an interrupted finalization. A readable set of files is not evidence that the owner committed a complete session.

A capture profile can select a [storage policy](0029-managed-storage.md#automatic-storage-tiering) for its archives. Only finalized archives are eligible for automatic moves. Observations retains the same object ID across tiers, so moving an archive requires neither rewriting the print record nor downsampling the capture.

Machines owns the [print recording threshold](../development/README.md#print-history-recording-policy). Capturing warm-up readings provisionally does not qualify an attempt as a recorded print. Attach an archive only to a verified session that meets the configured policy. The archive format and default limits are not decided here.

### Inputs to automations

Graph samples are not a recovery log. When an automation needs finer detail, Observations preserves the ordered inputs it needs, including outages, with stable identities and a bounded recovery window. Downsampling or clearing a graph must not silently discard pending inputs. If required inputs are no longer available, report a gap rather than reconstructing them from averages.

Keep [paired dryer evidence](../development/observations-dryer-inputs-v1.md) in the same owner database as measurements, as one indexed receipt per accepted projection. The [SQLite recovery trial](../development/observations-benchmark.md) preserved the committed reading and outage across a killed writer; the tier comparison saved no rows on the dryer workload. Neither establishes an age or size budget. A per-assignment counter orders commits without joining independently sampled graphs. Checking the retained prefix for holes costs a scan on new IDs and replay. Measure that cost and provision the recovery window separately from graph retention before enabling the detector adapter.

Show required inputs when enabling an automation. If the operator disables those inputs or selects insufficient detail, flag the affected automation as unavailable rather than silently overriding the capture policy. Turning off graph history alone does not disable separately enabled detector inputs. Live safety checks still require fresh evidence; disabling recording never grants permission to operate equipment.

For example, [Filament](0028-drying-sessions.md) reads dryer power changes and outages, not graph points. It commits its detector state, cursor, sessions and spool participation in its own database. Pruning the readings later does not remove those records. Observations neither interprets a drying cycle nor owns any resulting business action.

### Consequences

- One measurement can serve several authorized views and rules without several ingestion pipelines.
- Observations adds one database to back up. A failure affects all dependent histories. Surface missing coverage and reconcile after recovery; do not fall back to an app-local history or an external telemetry store.
- A spike shorter than a graph interval may not appear on the graph.

### Confirmation

- Test on SQLite and Postgres, bundled and standalone, with no collector. Prove two consumers can use one series without duplicating it or exposing unauthorized history.
- Assign one profile to multiple devices, edit it and verify that only inherited values change. Removing the assignment restores workshop defaults for those values without clearing device or series overrides.
- Check inherited settings, explicit off, idle-to-active transitions, disabling capture mid-session and re-enabling it without backfill. Verify a disabled buffer retains no new readings.
- Check sampling intervals, gaps, targets, summaries across retention tiers, printer removal and meter rebinding. Verify archive fidelity after graph pruning and partial coverage at a storage limit.
- Run the dryer detector with graph history off, then disable its required input. Verify that the interruption is visible and never inferred to be standby.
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

- [#89](https://github.com/prism3d-app/prism3d/issues/89) sets out the printer history view. [ADR 0020](0020-server-data-and-change-stream.md#the-workshops-stream) describes its browser notifications.
- [ADR 0010](0010-running-services.md#when-an-app-is-absent-or-restored) covers recovery across module databases.
- The [#612 benchmark](../development/observations-benchmark.md) measures candidate graph layouts, ordered recovery inputs and session archive encodings. It is proxy evidence, not a retention or archive-format decision. [#96](https://github.com/prism3d-app/prism3d/issues/96) can use the chart and archive evidence, and [#543](https://github.com/prism3d-app/prism3d/issues/543) the SQLite range-read and pruning evidence.

## Amendments

While this record is proposed, edit it in place. Once accepted, follow the [amendment rules](README.md#immutable-once-accepted).

None.
