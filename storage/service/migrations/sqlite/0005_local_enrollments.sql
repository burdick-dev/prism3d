create table storage_local_enrollments (
    location_id blob not null primary key references storage_locations (id),
    original_name text not null check (length(original_name) between 1 and 80)
) strict;
