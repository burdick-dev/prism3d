create table storage_installation (
    singleton integer primary key check (singleton = 1),
    lineage uuid not null,
    initial_location uuid not null
);
