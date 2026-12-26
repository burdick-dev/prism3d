-- Only a full selection can advance from protected to readable. Keep the
-- header as a non-reuse fence even for an empty or released selection.
create table storage_snapshot_sets (
    id blob primary key check (length(id) = 16),
    installation blob not null check (length(installation) = 16),
    timeline blob not null check (length(timeline) = 16),
    lineage blob not null check (length(lineage) = 16),
    selection blob not null check (length(selection) = 32),
    state integer not null check (state between 0 and 3)
) strict;

-- Record the physical version independently of the mutable routing pointer.
create table storage_snapshot_pins (
    snapshot_id blob not null references storage_snapshot_sets(id),
    owner_id blob not null check (length(owner_id) = 16),
    object_id blob not null references storage_writes(object_id),
    physical_id blob not null references storage_writes(object_id),
    location_id blob not null references storage_locations(id),
    bytes integer not null check (bytes >= 0),
    sha256 blob not null check (length(sha256) = 32),
    stamp blob not null check (length(stamp) = 32),
    primary key (snapshot_id, owner_id, object_id)
) strict;
create index storage_pinned_version on storage_snapshot_pins(physical_id, snapshot_id);
