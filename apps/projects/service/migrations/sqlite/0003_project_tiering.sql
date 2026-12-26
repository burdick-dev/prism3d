-- One current approval per project. Storage's fresh assignment revision is
-- also the operation ID. The destination is fixed before the first copy.
create table project_tier_moves (
    project_id blob not null primary key references projects(id) on delete cascade check (length(project_id) = 16),
    operation_id blob not null unique check (length(operation_id) = 16),
    profile_id blob not null check (length(profile_id) = 16),
    policy_id blob not null check (length(policy_id) = 16),
    policy_revision blob not null check (length(policy_revision) = 16),
    source_id blob not null check (length(source_id) = 16),
    location_revision blob not null check (length(location_revision) = 16),
    fingerprint blob not null check (length(fingerprint) = 32),
    eligible_since text not null,
    destination_id blob check (length(destination_id) = 16 and destination_id <> source_id),
    switched integer not null default 0 check (switched in (0, 1)),
    blocked_step integer check (blocked_step between 1 and 4),
    check (not switched or (destination_id is not null and blocked_step is null))
) strict;

create index project_tier_pending on project_tier_moves(project_id) where not switched;

create table project_tier_inputs (
    operation_id blob not null references project_tier_moves(operation_id) on delete cascade,
    digest blob not null check (length(digest) = 32),
    primary key (operation_id, digest)
) strict, without rowid;
