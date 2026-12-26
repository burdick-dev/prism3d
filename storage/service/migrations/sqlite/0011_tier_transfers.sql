-- One private destination write per source. Its write state and capacity
-- charge stay in storage_writes; a verified copy is not a publication.
create table storage_transfers (
    owner_id blob not null,
    write_id blob not null,
    source_object_id blob not null unique references storage_writes(object_id),
    source_location_id blob not null references storage_locations(id),
    subject_id blob not null check (length(subject_id) = 16),
    assignment_revision blob not null check (length(assignment_revision) = 16),
    policy_id blob not null check (length(policy_id) = 16),
    policy_revision blob not null check (length(policy_revision) = 16),
    finalized_ns integer not null check (finalized_ns >= 0),
    primary key (owner_id, write_id),
    foreign key (owner_id, write_id) references storage_writes(owner_id, write_id)
) strict;
