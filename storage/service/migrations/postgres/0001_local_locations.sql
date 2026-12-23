create table storage_locations (
    id uuid primary key,
    name text not null check (length(name) between 1 and 80),
    name_key text not null unique,
    revision uuid not null,
    root_key text not null unique,
    marker uuid not null unique
);
