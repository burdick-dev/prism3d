-- Projects keeps logical reachability; Storage owns location and object rows.
-- Pin the installation history before accepting any cross-owner receipts.
create table project_managed_storage (
    singleton boolean primary key default true check (singleton),
    lineage uuid not null,
    contract_version integer not null check (contract_version = 1)
);

-- Managed rows are only local references for Projects foreign keys and its
-- existing name projection. Storage does not share or query these rows.
alter table project_storage_locations
    drop constraint project_storage_locations_kind_check,
    drop constraint project_storage_locations_check,
    add constraint project_location_kind check (kind in ('deployment','external','filesystem','managed')),
    add constraint project_location_fields check (
        (kind = 'external' and bucket is not null and region is not null and credentials is not null)
        or (kind in ('deployment','filesystem','managed') and endpoint is null and bucket is null and region is null and credentials is null)
    ),
    -- Storage edit precondition last projected by Projects Settings.
    add column storage_revision uuid;

-- A content version can be shared by projects at this location. Journal its
-- write before calling Storage, including before a Projects transaction links
-- a revision to it. The object UUID is filled only from a verified receipt.
create table project_managed_objects (
    location_id uuid not null,
    digest bytea not null check (octet_length(digest) = 32),
    size bigint not null check (size >= 0),
    write_id uuid not null unique default gen_random_uuid(),
    object_id uuid unique,
    primary key (location_id, digest)
);

-- A last unlink is committed before Storage is called, and replay never
-- substitutes a new object for the exact reference that lost its last link.
create table project_managed_releases (
    id uuid primary key default gen_random_uuid(),
    object_id uuid not null unique,
    digest bytea not null check (octet_length(digest) = 32),
    size bigint not null check (size >= 0),
    last_attempt_at timestamptz
);

create index project_managed_releases_replay
    on project_managed_releases (last_attempt_at asc nulls first, id);
