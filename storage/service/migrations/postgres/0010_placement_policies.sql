-- No implicit policy or assignment for existing locations or objects.
create table storage_policies (
    id uuid primary key,
    revision uuid not null,
    name text not null check (length(name) between 1 and 80),
    name_key text not null unique,
    initial_id uuid not null references storage_locations(id),
    destination_id uuid references storage_locations(id),
    age_ns bigint check (age_ns >= 0),
    available_bytes bigint check (available_bytes >= 0),
    check (destination_id is null or destination_id <> initial_id),
    check ((destination_id is null and age_ns is null and available_bytes is null)
        or (destination_id is not null and (age_ns is null) <> (available_bytes is null)))
);

-- The accepted revision deliberately does not follow an Admin's edits.
create table storage_policy_assignments (
    owner_id uuid not null,
    subject_id uuid not null,
    revision uuid not null,
    policy_id uuid not null references storage_policies(id),
    policy_revision uuid not null,
    primary key (owner_id, subject_id)
);
create index storage_assigned_policy on storage_policy_assignments(policy_id);
