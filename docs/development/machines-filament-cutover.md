# Machines–Filament database boundary

[#537](https://github.com/burdick-dev/prism3d/issues/537) mounts the same
Filament module in the workshop process. The release supplies separate owner pools, three
Machines grants (current materials and changes, usage, conditional placement),
and the existing Host authorization. Only Machines owns equipment sessions.
The proxy's private socket carries client-address evidence for existing routes;
it is not used for module-to-module calls. Standalone and Supervisor keep local
hosts, and do not register a Machines consumer. An installed store that cannot
answer is not an omitted integration.

An installed bundle validates its owner schemas before it starts serving. If a
store fails while the release is running, the other owner does not acquire
its tables, reset its cursor or replay a device command. On reconnection
the owner resumes from its committed checkpoint.

## Owner data and recovery

- Machines commits the occupancy and drying feeds and publishes full usage
  revisions. The source serializes allocation and commit of contiguous
  positions. A bounded in-process wake prompts catch-up; startup and periodic
  reads cover lost or coalesced wakes. Filament applies source facts and advances
  the cursor in the same local transaction.
- Filament serializes usage, replacement, and corrections. The ledger retains
  the original calculation basis and actual deduction independently of the
  current spool. Neither current slot nor old print progress supplies historical
  attribution. Missing or ambiguous evidence is not a charge.
- The reverse read is a recoverable Filament inventory watermark, not a stream
  of equipment instructions or a second stock database. Machines invalidates its
  inventory-backed browser views on an advance, reset, or recovery after an
  unavailable owner. The notification carries no stock data. The owning Filament
  stream refreshes slot lookups without invalidating the Printers fleet list.
- Unrecognized, expired or divergent history is not an empty page; preserve the
  checkpoint and investigate the gap. The installed release protects at least
  30 days and the latest 100,000 positions **per feed** from pruning. Projection
  and ledger records needed for attribution are independent of that replay floor.
  After external verification of a divergent restore, while the owners are
  quiesced, fence the affected generation. Do not restart from a new floor or
  restore authorization from a cursor. Automatic multi-owner restore
  orchestration is not supplied by this boundary.

## Schema and release handoff

The fresh [Machines](../../apps/printers/service/migrations/)
and [Filament](../../apps/filament/service/migrations/)
baselines do not include the former shared bootstrap, Filament's bundle-only
steps or any shared-database repair. Each installed owner has its own default
SQLx history. Keep old backups with their matching binaries; these baselines
do not upgrade or import them. See [deployment](../../deploy/alpha/deployment.md) for
database URLs and recovery inputs.

On both engines, [browser change streams](module-boundary-inventory.md#postgres-notifications)
use committed owner-local records. Filament drains `filament_notices`;
Machines readers follow `printer_change_outbox` independently. Each owner
broadcasts in process. The second PostgreSQL migrations replace the original
`NOTIFY` helpers without changing the applied baselines.

On `reset` or reconnect the browser refreshes that owner's data. This does
not advance a backend checkpoint or replay a command. Shared routing and
multi-module recovery remain separate work under [#590](https://github.com/burdick-dev/prism3d/issues/590).

## Acceptance scenarios

| Obligation | Disposable evidence |
| --- | --- |
| Fresh and restarted owners contain only their own schema; links accept missing UUIDs; omitted owners have no tables | `prism3d --test workshop_records --test workshop_schema --test filament_release`, `filament-service --test application migrations::`, Compose recovery and Helm rendering |
| Ingress commits usage and deliveries catch up without reissuing equipment commands | `prism3d --test bambu usage_catches_up_on_a_separate_filament_database_after_consumer_restart` |
| Accounting applies replacement, correction, refund, stale and duplicate revisions, missing or ambiguous evidence | `filament-service --test owner_boundary` and printer domain tests |
| Positions/moves, interrupted or revised AMS drying, and reverse invalidation recover independently of notification delivery | `printer-service --lib`, `filament-service --test owner_boundary` and the packaged binary in `prism3d --test filament_release` |
| Concurrent placement and revoked or wrong grants refuse changes using the exact reviewed facts | `printer-service --lib`, Filament placement fixtures, browser placement tests |
| Host sensor binding, outage/recovery and measurements work with no shared data pool | `filament-service --test locations home_assistant::split` |
| Existing sign-in, public Filament/Spoolman contracts, client-address trust, standalone and Supervisor | Application/public/Spoolman Rust suites, hand-written OpenAPI checks, and local workshop/standalone/ingress browser suites |

The candidate PR records the actual commands run and their results; this table
lists what must be exercised, not a claim that a CI pass covers all cases.
