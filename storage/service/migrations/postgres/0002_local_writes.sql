create table storage_write_budget (
    singleton integer primary key check (singleton = 1),
    reserved_bytes bigint not null check (reserved_bytes >= 0)
);

insert into storage_write_budget values (1, 0);

create table storage_writes (
    owner_id uuid not null,
    write_id uuid not null,
    object_id uuid not null unique,
    location_id uuid not null references storage_locations (id),
    bytes bigint not null check (bytes >= 0),
    sha256 bytea not null check (length(sha256) = 32),
    state smallint not null check (state between 0 and 3),
    stamp bytea check (length(stamp) = 32),
    primary key (owner_id, write_id),
    check ((state in (2, 3)) = (stamp is not null))
);
