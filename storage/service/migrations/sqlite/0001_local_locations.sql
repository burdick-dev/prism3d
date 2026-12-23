-- SQLx encodes UUIDs as 16-byte blobs on SQLite.
create table storage_locations (
    id blob not null primary key check (length(id) = 16),
    name text not null check (length(name) between 1 and 80),
    name_key text not null unique,
    revision blob not null check (length(revision) = 16),
    root_key text not null unique,
    marker blob not null unique check (length(marker) = 16)
) strict;
