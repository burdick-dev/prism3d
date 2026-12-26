-- One private destination write per source. Its write state and capacity
-- charge stay in storage_writes; a verified copy is not a publication.
create table storage_transfers (
    owner_id uuid not null,
    write_id uuid not null,
    source_object_id uuid not null unique references storage_writes(object_id),
    source_location_id uuid not null references storage_locations(id),
    subject_id uuid not null,
    assignment_revision uuid not null,
    policy_id uuid not null,
    policy_revision uuid not null,
    finalized_ns bigint not null check (finalized_ns >= 0),
    primary key (owner_id, write_id),
    foreign key (owner_id, write_id) references storage_writes(owner_id, write_id)
);
