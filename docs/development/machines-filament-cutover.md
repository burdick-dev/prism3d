# Machines–Filament PostgreSQL boundary

[#537](https://github.com/burdick-dev/prism3d/issues/537) mounts the same
Filament module in the workshop process. The release supplies two pools, three
Machines grants (current materials and changes, usage, conditional placement),
and the existing Host authorization. Only Machines owns equipment sessions.
The proxy's private socket carries client-address evidence for existing routes;
it is not used for module-to-module calls. Standalone and Supervisor keep local
hosts, and do not register a Machines consumer. An installed store that cannot
answer is not an omitted integration.

An installed bundle validates both schemas before it starts serving. If a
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

The old workshop `0001` created both owners' tables and foreign keys. Filament
`0012` wrote `printers` and `0032` could create a peer view. Those files stay
byte-for-byte in their owners' `migration-history` directories; they are not
part of the maintained fresh workshop bootstrap. Existing standalone checksum
validation remains in place. No cross-owner data is copied implicitly, and the
old workshop database is refused rather than edited or treated as an empty
inventory. Keep old backups with their matching binaries. See
[deployment](../guides/deployment.md) for the separate database URLs.

[#539](https://github.com/burdick-dev/prism3d/issues/539) still owns the
generalized single per-owner baseline and provisioning across all installed
owners; Host, Projects and Production store layout is not redesigned here.
[#540](https://github.com/burdick-dev/prism3d/issues/540) still owns local browser
change streams. Neither local SSE `NOTIFY` channel is a cross-owner truth or a
replay checkpoint. [#590](https://github.com/burdick-dev/prism3d/issues/590)
still owns shared routing and the multi-module recovery protocol. The boundary
uses the same source/generation, outage, bounded replay, and no-command
semantics without adding a broker. SQLite and SeaQuery are not part of this
cutover.

## Acceptance scenarios

| Obligation | Disposable evidence |
| --- | --- |
| Fresh and restarted owners cannot query peer tables; links accept missing UUIDs; legacy shared history is unchanged on refusal | `prism3d --test workshop_records --test workshop_schema --test filament_release`, `filament-service --test application migrations::`, Compose recovery and Helm rendering |
| Ingress commits usage and deliveries catch up without reissuing equipment commands | `prism3d --test bambu usage_catches_up_on_a_separate_filament_database_after_consumer_restart` |
| Accounting applies replacement, correction, refund, stale and duplicate revisions, missing or ambiguous evidence | `filament-service --test owner_boundary` and printer domain tests |
| Positions/moves, interrupted or revised AMS drying, and reverse invalidation recover independently of notification delivery | `printer-service --lib`, `filament-service --test owner_boundary` and the packaged binary in `prism3d --test filament_release` |
| Concurrent placement and revoked or wrong grants refuse changes using the exact reviewed facts | `printer-service --lib`, Filament placement fixtures, browser placement tests |
| Host sensor binding, outage/recovery and measurements work with no shared data pool | `filament-service --test locations home_assistant::split` |
| Existing sign-in, public Filament/Spoolman contracts, client-address trust, standalone and Supervisor | Application/public/Spoolman Rust suites, hand-written OpenAPI checks, and local workshop/standalone/ingress browser suites |

The candidate PR records the actual commands run and their results; this table
lists what must be exercised, not a claim that a CI pass covers all cases.
