-- Only a full selection can advance from protected to readable. Keep the
-- header as a non-reuse fence even for an empty or released selection.
create table storage_snapshot_sets (
    id uuid primary key,
    installation uuid not null,
    timeline uuid not null,
    lineage uuid not null,
    selection bytea not null check (octet_length(selection) = 32),
    state smallint not null check (state between 0 and 3)
);

-- Record the physical version independently of the mutable routing pointer.
create table storage_snapshot_pins (
    snapshot_id uuid not null references storage_snapshot_sets(id),
    owner_id uuid not null,
    object_id uuid not null references storage_writes(object_id),
    physical_id uuid not null references storage_writes(object_id),
    location_id uuid not null references storage_locations(id),
    bytes bigint not null check (bytes >= 0),
    sha256 bytea not null check (octet_length(sha256) = 32),
    stamp bytea not null check (octet_length(stamp) = 32),
    primary key (snapshot_id, owner_id, object_id)
);
create index storage_pinned_version on storage_snapshot_pins(physical_id, snapshot_id);
