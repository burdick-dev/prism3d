-- All foreign keys are local. Host, Projects and Machines IDs are references,
-- not access to a peer store or authority to execute work.
create table submissions (
    id uuid primary key default gen_random_uuid(),
    submitter uuid not null,
    grant_revision uuid not null,
    submission_key uuid not null,
    created_at timestamptz not null default clock_timestamp(),
    unique (submitter, submission_key)
);

create table plate_requests (
    id uuid primary key,
    submission_id uuid not null references submissions(id),
    position bigint generated always as identity unique,
    artifact_id uuid,
    project_id uuid,
    revision_id uuid,
    snapshot_id uuid,
    plate_number bigint check (plate_number between 1 and 4294967295),
    copies integer not null check (copies > 0),
    requirements jsonb not null check (
        (requirements->>'format' in ('gcode', 'bgcode', 'sliced_3mf')) is true
    ),
    priority integer not null default 0,
    assigned_printer uuid,
    check (num_nonnulls(artifact_id, revision_id) = 1),
    check ((project_id is null) = (revision_id is null)),
    check (snapshot_id is null or revision_id is not null),
    check ((requirements->>'format' = 'sliced_3mf') = (plate_number is not null))
);
create index plate_requests_by_submission on plate_requests (submission_id, position);

create type plate_outcome as enum ('accepted', 'failed', 'cancelled', 'rejected');
create table reservations (
    id uuid primary key,
    request_id uuid not null references plate_requests(id),
    printer_id uuid not null,
    replaces uuid unique,
    claimed_at timestamptz not null default clock_timestamp(),
    outcome plate_outcome,
    decided_at timestamptz,
    rejection_reason text,
    unique (request_id, id),
    foreign key (request_id, replaces) references reservations(request_id, id),
    check (id <> request_id and replaces <> id),
    check ((outcome is null) = (decided_at is null)),
    check ((outcome is not distinct from 'rejected') = (rejection_reason is not null))
);
create unique index reservations_busy_machine on reservations (printer_id) where outcome is null;

-- An intent precedes any dependent queue work. In particular it is not a
-- plate_request, and neither the intent nor a missing reply releases a hold.
-- This journal enrolls only loose G-code; plate and format are fixed by shape.
create table request_input_preparations (
    request_id uuid primary key,
    submitter uuid not null,
    artifact_id uuid not null,
    projects_store uuid not null,
    projects_generation uuid not null,
    original_id uuid not null,
    original_digest bytea not null check (octet_length(original_digest) = 32),
    original_size bigint not null check (original_size > 0)
);
