# Production's bundled queue

The workflow-enabled Prism3D bundle registers `GET /api/production/queue`. It is
the existing signed-in workshop view: a Member or Admin sees operational
counts and reservation status, not submitter IDs or links to files. The
`after` cursor is a queue position; a page still contains at most 50 requests.
It does not accept a write. The no-workflow and no-Projects releases register
neither the route nor a Production database. Filament is not needed for the
queue.

[The Production library](../../apps/production/service) reads its own
Postgres database. Host issues the original caller proof and verifies
`ViewProduction`; [its submitter adapter](../../host/service/src/identity/production.rs)
checks the exact recorded profile and grant revision for `access_hold`. A
missing, suspended or changed grant holds the row. If a required owner cannot
verify the answer, the request fails rather than returning an empty or partial
queue. The viewer's original session is checked again before disclosing the
page. The reads grant no rights to write or start.

[Deployment](../guides/deployment.md#workshop-profiles-and-health) selects a
separate Production database and the Host grant history. Startup refuses a
nonempty legacy workshop queue before initializing a replacement. It does not
move legacy work or modify its records. Ordinary restarts retain the installed
history UUID; rotate it after a divergent Host restore so an old grant cannot
appear current. This is an operator-supplied restore boundary, not automatic
rollback detection.

## Internal request input preparation

The Production store journals the exact Projects binding for an intended
loose-G-code request before calling Projects' `prepare` with the original
authorized caller. The intent is not queue work and does not reserve a machine.
Only the call that inserted the intent can ask Projects to acquire that
request's hold; another call cannot overwrite the intent or repeat acquisition.

After interruption, the internal reader reconstructs the exact lookup from
that journal and asks Projects for committed status with its recovery grant.
No human session is needed or reconstructed. An absent hold remains
unconfirmed: the original call may still commit. Neither absence nor an
unavailable owner permits replay, release or dispatch. This seam is exercised
with disposable owners; it is not mounted in the package and does not enroll
execution holds or publish submissions.

## What remains in #569

The old workflow's Rust writers are now
[integration fixtures only](../../crates/prism3d/tests/production/legacy).
The packaged release had no submission, staging, confirmation or start
caller. Projects' compatibility socket and My Designs are unchanged.
Machines still uses the legacy [acknowledged-attempt correlation](../../apps/printers/service/src/printers/job_records.rs)
and [print history view](../../crates/prism3d/migrations/0060_print_recording.sql);
the workshop keeps the historical tables, and the new queue never reads them
to serve requests.

Machines publishes [qualified print observations](module-contracts.md#machines-recorded-prints-v1),
but the transfer, review, attempt and outcome journal and verified v1
associations are still missing. Preserve correlation before removing the
legacy joins or foreign keys. Projects has `resolve`, `prepare` and `status`
for loose input but not protected execution reads or reconciliation. A real
handoff requires one ordered fence
covering all relevant writers and exclusion through the device handoff.
Projects still runs out of process in this bundle, and the current U1
filename-only start does not supply a conditional handoff. Do not register a
start caller or substitute the fixture loopback send for that evidence.
See [protected dispatch v1](protected-dispatch-v1.md).
