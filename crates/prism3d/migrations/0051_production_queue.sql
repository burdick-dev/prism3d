-- The workshop owns demand, not the bytes or the printer's observation log.
-- Keep the submitter identity even when a profile is removed: losing access
-- holds work, it does not erase it or give it to the next operator.
create table production_submissions (
    id uuid primary key default gen_random_uuid(),
    submitter uuid not null,
    grant_version bigint not null,
    submission_key uuid not null,
    created_at timestamptz not null default clock_timestamp(),
    unique (submitter, submission_key)
);

-- One row per selected plate, not per object or requested copy. The ID is
-- also the stable pending reference acquired from Projects by the workflow.
create table production_requests (
    id uuid primary key,
    submission_id uuid not null references production_submissions(id),
    position bigint generated always as identity unique,
    artifact_id uuid,
    project_id uuid,
    revision_id uuid,
    snapshot_id uuid,
    plate_number bigint check (plate_number between 1 and 4294967295),
    copies integer not null check (copies > 0),
    requirements jsonb not null check (requirements ? 'format' and
        requirements->>'format' in ('gcode', 'bgcode', 'sliced_3mf')),
    priority integer not null default 0,
    assigned_printer uuid,
    check (num_nonnulls(artifact_id, revision_id) = 1),
    check ((project_id is null) = (revision_id is null)),
    check (snapshot_id is null or revision_id is not null),
    check ((requirements->>'format' = 'sliced_3mf') = (plate_number is not null))
);
create index production_group on production_requests (submission_id, position);

-- A claim reserves exactly one copy and one printer. It is NOT a command.
-- A failed copy stays outstanding until someone explicitly replaces its job.
create type production_outcome as enum ('accepted', 'failed', 'cancelled', 'rejected');
create table production_jobs (
    id uuid primary key,
    request_id uuid not null references production_requests(id),
    printer_id uuid not null,
    replaces uuid unique,
    claimed_at timestamptz not null default clock_timestamp(),
    outcome production_outcome,
    decided_at timestamptz,
    rejection_reason text,
    unique (request_id, id),
    foreign key (request_id, replaces) references production_jobs(request_id, id),
    check (replaces <> id),
    check ((outcome is null) = (decided_at is null)),
    check ((outcome is not distinct from 'rejected') = (rejection_reason is not null))
);
create unique index production_busy_printer on production_jobs (printer_id) where outcome is null;
