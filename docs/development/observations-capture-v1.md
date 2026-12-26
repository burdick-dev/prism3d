# Observations capture policy v1

[ADR 0013](../adr/0013-sampled-readings.md#capture-policy) separates the
live reading from what the workshop records. The
[contract](../../crates/contracts/src/observations/capture_v1.rs) and
[Observations policy](../../observations/service/src/capture.rs) implement
that decision in process. No installed product uses this policy yet.

## Editing and preview

Only the trusted owner holds `Capture`. Expose `settings`, `preview` and
`apply` to the Settings adapter, not the producer registry or buffers. Each
operation checks `Action::Administer` with the registered Host identity using
the current caller. A preview is not a permission to save.

1. Start with a copy of `Settings`. Create named profiles from sparse schedules
   or presets. Monitoring only explicitly disables all recording. Diagnostics
   selects full history; Full archival selects full archive input. Both inherit
   all other purposes. None changes polling or the print recording threshold.
2. Assign the same profile ID to several devices in one edit. Each device is
   scoped by source and generation. Remove an assignment to return to workshop
   choices without deleting overrides. Each `(phase, purpose)` resolves
   separately: exact series, device, assigned profile, workshop. Delete a
   cell to inherit; `Off` wins like any other value. Missing workshop cells
   are off. `resolve` supplies the value and its origin.
3. Preview the proposed settings against all registered series, including
   currently inactive phases. Each changed cell shows its previous and proposed
   origins and values. Detector changes also identify the affected rule inputs
   on each exact binding. Masked cells do not change.
4. Apply the entire edit against its original revision. Every accepted edit,
   registration or retirement invalidates that revision. Refresh after a
   conflict; never retry by transplanting the stale edit onto a fresh token.
   A missing profile, invalid name, stale revision or failed authorization
   changes nothing.

## One capture window

The release supplies one trusted, serialized policy per installation. Start
with recording off. Register a normalized [series](observations-measurements-v1.md)
once with its complete set of current resource bindings and detector
requirements. Give the producer only its matching grant. Retire a removed
series before replacing its source. Re-register on a binding change, not on a
profile edit: this fences the prior grant and starts a fresh sampling window
and pre-event buffer. Before ending a window, account for any coverage loss.
These owner operations do not replace source activation, a binding fence,
or authorization for any read.

- The owner supplies effective times, not the Settings client. An edit or
  transition cannot predate a selected observation in the affected window.
  Validate source clocks before capture; do not trust future timestamps.
  Report phase transitions even during silence. A mode change starts a new
  sampling baseline.
  An unrelated change does not. Inputs older than the current mode window
  cannot fill its gaps. Call `select` once per new normalized input, **not**
  on replay or retry. Feed live safety checks independently of its result.
- `Full` selects every received input in scope. `OnChange` compares the whole
  reading, including target, quality and availability. Interval sampling uses
  observation time since the last selection and keeps explicit outage and
  recovery edges even inside the interval. Late evidence can be selected
  without moving the change baseline or interval timer backwards. Compare
  consecutive arrivals as well, so an outage and recovery in one delayed
  batch both survive. If a late change means a skipped observation could
  have been the recovery, report interrupted coverage rather than backfill.
  Unchanged readings advance the change baseline, not the interval timer.
  No timer manufactures a value.
- `select` identifies the purposes sharing this input. Only the pre-event
  buffer retains a window of readings here, capped at the configured number
  per series, oldest arrival evicted first. Off stops additions without
  erasing prior evidence. Never infer archive selection from a buffered or
  graphed value.
- `interrupted` records a disabled span even without an input. An archive
  that skipped a reading cannot claim lossless coverage. `rule_inputs`
  distinguishes current eligibility from a prior policy interruption. A late
  input outside the detector window breaks continuity only for rules whose
  bindings include that time. It does not change their configured eligibility.
  A change edge cannot prove periodic evidence and periodic samples cannot
  prove every change. Do not raise the capture rate to satisfy a rule.
  Sufficient policy alone says nothing about freshness, outages, successful
  storage or safe operation.

## Integration boundary

The policy is an in-memory decision, not a durable writer. Before cutover,
persist the approved configuration and coverage boundaries in Observations,
order authorization, edits and binding changes against acceptance, and commit
the selected purposes with retry evidence. Do not first submit every reading
to the existing unrestricted journal: that would record disabled input.
An interrupted window must survive restart or be reported as unknown.
[Printer history](https://github.com/prism3d-app/prism3d/issues/615),
[archive finalization](https://github.com/prism3d-app/prism3d/issues/620)
and [Settings](https://github.com/prism3d-app/prism3d/issues/624) are separate
integrations. No archive format or storage limit is selected here.

Run `cargo test --locked -p prism3d-contracts --test capture_v1` for the public
choices and `cargo test --locked -p prism3d-observations --test capture` for
the fixture producers, Host decisions, previews, transitions and binding changes.
