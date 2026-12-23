create table storage_installation (
    singleton integer primary key check (singleton = 1),
    lineage blob not null,
    initial_location blob not null
) strict;
