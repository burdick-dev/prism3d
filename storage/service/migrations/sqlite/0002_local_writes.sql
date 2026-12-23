create table storage_write_budget (
    singleton integer not null primary key check (singleton = 1),
    reserved_bytes integer not null check (reserved_bytes >= 0)
) strict;

insert into storage_write_budget values (1, 0);

create table storage_writes (
    owner_id blob not null check (length(owner_id) = 16),
    write_id blob not null check (length(write_id) = 16),
    object_id blob not null unique check (length(object_id) = 16),
    location_id blob not null references storage_locations (id),
    bytes integer not null check (bytes >= 0),
    sha256 blob not null check (length(sha256) = 32),
    state integer not null check (state between 0 and 3),
    stamp blob check (length(stamp) = 32),
    primary key (owner_id, write_id),
    check ((state in (2, 3)) = (stamp is not null))
) strict;
