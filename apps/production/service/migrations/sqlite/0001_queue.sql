-- UUIDs are SQLx BLOBs. Peer IDs do not confer authority. Foreign keys are
-- local and enabled on every connection.
create table submissions (
    id blob not null primary key default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(id) = 16),
    submitter blob not null check (length(submitter) = 16),
    grant_revision blob not null check (length(grant_revision) = 16),
    submission_key blob not null check (length(submission_key) = 16),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    unique (submitter, submission_key)
) strict;

create table plate_requests (
    -- Do not reuse a position after a deletion: clients page by this cursor.
    position integer primary key autoincrement,
    id blob not null unique check (length(id) = 16),
    submission_id blob not null references submissions(id) check (length(submission_id) = 16),
    artifact_id blob check (length(artifact_id) = 16),
    project_id blob check (length(project_id) = 16),
    revision_id blob check (length(revision_id) = 16),
    snapshot_id blob check (length(snapshot_id) = 16),
    plate_number integer check (plate_number between 1 and 4294967295),
    copies integer not null check (copies between 1 and 2147483647),
    requirements text not null check (
        json_valid(requirements)
        and (requirements->>'format' in ('gcode', 'bgcode', 'sliced_3mf')) is true
    ),
    priority integer not null default 0 check (priority between -2147483648 and 2147483647),
    assigned_printer blob check (length(assigned_printer) = 16),
    check ((artifact_id is not null) + (revision_id is not null) = 1),
    check ((project_id is null) = (revision_id is null)),
    check (snapshot_id is null or revision_id is not null),
    check ((requirements->>'format' = 'sliced_3mf') = (plate_number is not null))
) strict;
create index plate_requests_by_submission on plate_requests (submission_id, position);

create table reservations (
    id blob not null primary key check (length(id) = 16),
    request_id blob not null references plate_requests(id) check (length(request_id) = 16),
    printer_id blob not null check (length(printer_id) = 16),
    replaces blob unique check (length(replaces) = 16),
    claimed_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    outcome text check (outcome in ('accepted', 'failed', 'cancelled', 'rejected')),
    decided_at text,
    rejection_reason text,
    unique (request_id, id),
    foreign key (request_id, replaces) references reservations(request_id, id),
    check (id <> request_id and replaces <> id),
    check ((outcome is null) = (decided_at is null)),
    check ((outcome is 'rejected') = (rejection_reason is not null))
) strict;
create unique index reservations_busy_machine on reservations (printer_id) where outcome is null;

-- An internal, durable loose G-code intent, not a plate request or reservation.
create table request_input_preparations (
    request_id blob not null primary key check (length(request_id) = 16),
    submitter blob not null check (length(submitter) = 16),
    artifact_id blob not null check (length(artifact_id) = 16),
    projects_store blob not null check (length(projects_store) = 16),
    projects_generation blob not null check (length(projects_generation) = 16),
    original_id blob not null check (length(original_id) = 16),
    original_digest blob not null check (length(original_digest) = 32),
    original_size integer not null check (original_size > 0)
) strict;
