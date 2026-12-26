-- The initial root remains the bootstrap identity. A suggestion is opt-in
-- for new allocations only, not a change to any owner's saved binding.
alter table storage_installation add column suggested_location blob references storage_locations(id);
alter table storage_installation add column suggestion_revision blob
    check (suggestion_revision is null or length(suggestion_revision) = 16)
    check ((suggestion_revision is null) = (suggested_location is null));
