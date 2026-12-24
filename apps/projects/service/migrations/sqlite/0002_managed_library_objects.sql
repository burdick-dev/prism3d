-- Projects keeps logical reachability; Storage owns location and object rows.
-- Pin the installation history before accepting any cross-owner receipts.
create table project_managed_storage (
    singleton integer not null primary key default 1 check (singleton = 1),
    lineage blob not null check (length(lineage) = 16),
    contract_version integer not null check (contract_version = 1)
) strict, without rowid;

-- Managed rows are only local references for Projects foreign keys and its
-- existing name projection. Storage does not share or query these rows.
drop trigger project_no_managed_location_insert;
drop trigger project_no_managed_location_update;
-- Storage edit precondition last projected by Projects Settings.
alter table project_storage_locations
    add column storage_revision blob check (length(storage_revision) = 16);

-- A content version can be shared by projects at this location. Journal its
-- write before calling Storage, including before a Projects transaction links
-- a revision to it. The object UUID is filled only from a verified receipt.
create table project_managed_objects (
    location_id blob not null check (length(location_id) = 16),
    digest blob not null check (length(digest) = 32),
    size integer not null check (size >= 0),
    write_id blob not null unique default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(write_id) = 16),
    object_id blob unique check (length(object_id) = 16),
    primary key (location_id, digest)
) strict;

-- A last unlink is committed before Storage is called, and replay never
-- substitutes a new object for the exact reference that lost its last link.
create table project_managed_releases (
    id blob not null primary key default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(id) = 16),
    object_id blob not null unique check (length(object_id) = 16),
    digest blob not null check (length(digest) = 32),
    size integer not null check (size >= 0),
    last_attempt_at text
) strict;

-- SQLite ASC already orders NULLs first.
create index project_managed_releases_replay
    on project_managed_releases (last_attempt_at, id);
