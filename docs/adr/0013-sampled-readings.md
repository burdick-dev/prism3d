# Keep sampled readings in Postgres

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

The history view (#89) graphs a reading and its target over a chosen range, with the current, average, minimum, and maximum. Today the printer service keeps recent readings in memory. A restart loses them, and they don't reach back as far as the view's longer ranges.

ADR 0001 says the workshop screen does not read the service telemetry store. ADR 0007 says raw printer payloads are not stored as the workshop history. The design mandates say a finished job does not keep a temperature sample for every second. Where should the printer service keep readings for the history view, and in what form?

## Decision Drivers

- The graph has to cover the view's longest range and survive a restart of the service.
- The workshop screen does not read the service telemetry store (ADR 0001).
- Prism3D stores its own description of a printer, not the printer's payload (ADR 0007).
- A graph shows a few hundred points, so samples much finer than that add storage without adding detail.
- The service should not gain a second database or a new store to run.

## Considered Options

- Keep readings in memory, as today
- Sample Prism3D's readings into Postgres at a fixed interval, and prune them past a retention period
- Store every poll in Postgres
- Keep readings in a time-series store, such as TimescaleDB or Prometheus
- Read the service's OpenTelemetry metrics

## Decision Outcome

Chosen option: "Sample Prism3D's readings into Postgres at a fixed interval, and prune them past a retention period", because it covers every range the view offers, survives a restart, and uses the database the service already has.

- **What is kept:** Prism3D's own readings, not the printer's payload:
  - each heater's temperature and target, keyed as the card names it: a toolhead's label, `nozzle`, `bed`, or `chamber`;
  - each fan's speed, keyed `fan:` and the fan's label.

  Another reading the card shows as a tile can join under the same rules.
- **Where:** the printer service writes and reads them in its own Postgres schema. The screen gets them through the service's history API, never from the telemetry store.
- **How often:** one sample per interval for each connected printer, whatever it is doing. The sample is the reading at that time. The printer service sets the interval: coarse enough that a printer's samples stay far below one per poll, and fine enough that the view's shortest range still holds enough samples to draw a line.
- **Gaps:** no sample is written while a printer is unreachable. Where samples are further apart than a few intervals, the graph breaks its line.
- **How long:** the printer service sets the retention period, at least as long as the view's longest range, and deletes older samples. Removing a printer deletes its samples.
- **Jobs:** samples are not part of a job's record. A job keeps its events (ADR 0007), and the history view finds a job's stretch of samples by its start and end.
- **Summaries:** the current value is the newest sample. The average, minimum, and maximum are worked out from every sample in the range before the points are averaged down for the graph.

### Consequences

- Good, because the history view's ranges are covered, and a restart doesn't lose them.
- Good, because no new store is run, and the telemetry store stays out of the screen.
- Good, because the size is bounded by the interval, the retention period, and the number of readings.
- Bad, because a spike shorter than the interval may not show.
- Bad, because the in-memory history goes, and with it the finer samples it keeps during a print.

### Confirmation

- History is read from a Postgres table that holds Prism3D's series keys, values, and targets, with no column for a printer's payload.
- No sample is older than the retention period, and no printer has two samples in the same interval.
- The retention period is at least the view's longest range, and the interval leaves the shortest range enough samples to draw a line.
- The screen's history requests go to the printer service, not to the telemetry store.
- Review rejects storing every poll, keeping samples without pruning them, and storing a printer's raw payload as history.

## Pros and Cons of the Options

### Keep readings in memory, as today

- Good, because it needs no schema and costs nothing to write.
- Bad, because a restart loses the history.
- Bad, because holding the longest range in memory grows with every printer.

### Sample Prism3D's readings into Postgres at a fixed interval, and prune them past a retention period

- Good, because it fills every range and survives a restart.
- Good, because Postgres is already run, backed up, and migrated with SQLx (ADR 0007).
- Bad, because the service writes samples for every printer and prunes old ones.

### Store every poll in Postgres

- Good, because nothing between polls is lost.
- Bad, because it writes many more rows than a graph can show.
- Bad, because it goes against the mandate that a job does not keep a sample for every second.

### Keep readings in a time-series store, such as TimescaleDB or Prometheus

- Good, because such a store is built for this, with downsampling and retention.
- Bad, because it is another store, or a Postgres extension, to run, back up, and upgrade on every install, including Docker Compose (ADR 0006).

### Read the service's OpenTelemetry metrics

- Good, because the service may already emit them.
- Bad, because ADR 0001 says the workshop screen does not read the telemetry store, and an install without one would have no history.

## More Information

- #89 sets out the history view and its ranges.
- ADR 0001, ADR 0006, and ADR 0007 set the stores this decision uses.
- Look at this again if samples start to cost real storage, or if a graph needs detail finer than the interval.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
