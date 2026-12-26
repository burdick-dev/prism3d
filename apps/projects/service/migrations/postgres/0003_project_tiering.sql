-- One current approval per project. Storage's fresh assignment revision is
-- also the operation ID. The destination is fixed before the first copy.
create table project_tier_moves (
    project_id uuid primary key references projects(id) on delete cascade,
    operation_id uuid not null unique,
    profile_id uuid not null,
    policy_id uuid not null,
    policy_revision uuid not null,
    source_id uuid not null,
    location_revision uuid not null,
    fingerprint bytea not null check (octet_length(fingerprint) = 32),
    eligible_since timestamptz not null,
    destination_id uuid check (destination_id <> source_id),
    switched boolean not null default false,
    blocked_step smallint check (blocked_step between 1 and 4),
    check (not switched or (destination_id is not null and blocked_step is null))
);

create index project_tier_pending on project_tier_moves(project_id) where not switched;

-- Preserve destination publications through prolonged outages. These are
-- retry holds, not committed project revisions or physical deletion rights.
create table project_tier_inputs (
    operation_id uuid not null references project_tier_moves(operation_id) on delete cascade,
    digest bytea not null check (octet_length(digest) = 32),
    primary key (operation_id, digest)
);
