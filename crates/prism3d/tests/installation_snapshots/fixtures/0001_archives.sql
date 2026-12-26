-- Test-only Observations inventory, not a service migration.
create table archives (
    object blob primary key check (length(object) = 16),
    size integer not null check (size >= 0),
    digest blob not null check (length(digest) = 32)
) strict;
