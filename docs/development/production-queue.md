# Production's bundled queue

The opt-in workflow profile registers `GET /api/production/queue`. This is
inactive scaffolding, not a current Production workflow. With it installed,
a signed-in Member or Admin can read operational
counts and reservation status, not submitter IDs or links to files. The
`after` cursor is a queue position; a page still contains at most 50 requests.
It does not accept a write. The no-workflow and no-Projects releases register
neither the route nor a Production database. Filament is not needed for the
queue.

[The Production library](../../apps/production/service) reads its own
SQLite or PostgreSQL database. Host issues the original caller proof and verifies
`ViewProduction`; [its submitter adapter](../../host/service/src/identity/production.rs)
checks the exact recorded profile and grant revision for `access_hold`. A
missing, suspended or changed grant holds the row. If a required owner cannot
verify the answer, the request fails rather than returning an empty or partial
queue. The viewer's original session is checked again before disclosing the
page. The reads grant no rights to write or start.

## Owner configuration

An explicitly enabled `WORKFLOW_PROFILE=with_workflow` with Projects installed
uses `PRISM3D_PRODUCTION_SQLITE_PATH` for a dedicated SQLite file
(`production.sqlite3` relative to the working directory by default). Leave
`PRISM3D_PRODUCTION_DATABASE_URL` **unset** for SQLite. Set it to a PostgreSQL
connection URL naming a separate Production database to opt in; an empty,
invalid, unreachable or wrong-owner selection fails startup without falling back.
The one-shot `prism3d migrate` command and normal startup use the same owner
selection and SQLx baselines. This is for fresh databases; it does not import
or switch data between engines.

The full [Compose and chart packages](../guides/deployment.md#workshop-profiles-and-health)
still explicitly configure PostgreSQL for Production. Packaging SQLite defaults
and persistent file placement are tracked by [#544](https://github.com/burdick-dev/prism3d/issues/544).
Neither omission profile opens a Production database, even if its settings are
present.

Keep `PRISM3D_HOST_GRANT_HISTORY` set to the same non-nil UUID across ordinary
restarts. Rotate it after a divergent Host restore so an old grant cannot appear
current. This is an operator-supplied restore boundary, not automatic rollback
detection.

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

## Shipped behavior and fresh baselines

The packaged release has no submission, staging, confirmation or start
caller. Projects' compatibility socket and My Designs are unchanged.

Machines records physical prints regardless of whether the queue is installed.
The observer does not read old acknowledgements, and `recorded_prints`
contains only physical print facts.

The [#539](https://github.com/burdick-dev/prism3d/issues/539) owner baselines
omit the obsolete Workshop `production_submissions`,
`production_requests`, `production_jobs`, `production_bed_reviews`, and
`production_start_authorizations` tables and their types, indexes, and
constraints; omit the unused `jobs.dispatch_review_id` column and unique
constraint. The queue starts from its own baseline without consulting those
tables. There is no compatibility layout or import of legacy data.

The [Machines v1 feed](module-contracts.md#machines-recorded-prints-v1)
publishes qualified physical observations. It must not promote legacy links
to verified v1 associations. A new protected workflow is outside #569 and
is not a prerequisite for the queue or its packaging.
