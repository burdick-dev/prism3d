-- No implicit policy or assignment for existing locations or objects.
create table storage_policies (
    id blob not null primary key check (length(id) = 16),
    revision blob not null check (length(revision) = 16),
    name text not null check (length(name) between 1 and 80),
    name_key text not null unique,
    initial_id blob not null references storage_locations(id),
    destination_id blob references storage_locations(id),
    age_ns integer check (age_ns >= 0),
    available_bytes integer check (available_bytes >= 0),
    check (destination_id is null or destination_id <> initial_id),
    check ((destination_id is null and age_ns is null and available_bytes is null)
        or (destination_id is not null and (age_ns is null) <> (available_bytes is null)))
) strict;

-- The accepted revision deliberately does not follow an Admin's edits.
create table storage_policy_assignments (
    owner_id blob not null check (length(owner_id) = 16),
    subject_id blob not null check (length(subject_id) = 16),
    revision blob not null check (length(revision) = 16),
    policy_id blob not null references storage_policies(id),
    policy_revision blob not null check (length(policy_revision) = 16),
    primary key (owner_id, subject_id)
) strict;
create index storage_assigned_policy on storage_policy_assignments(policy_id);
