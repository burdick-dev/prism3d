-- Existing destinations keep their deployment limits and start with warnings off.
alter table storage_locations add column quota_bytes integer check (quota_bytes > 0);
alter table storage_locations add column warning_bytes integer check (warning_bytes >= 0);
alter table storage_locations add column warning_percent integer
    check (warning_percent between 1 and 100)
    check (warning_percent is null or warning_bytes is null);
