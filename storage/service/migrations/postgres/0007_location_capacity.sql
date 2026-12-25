-- The singleton now orders local admissions, not bytes on unrelated volumes.
alter table storage_write_budget rename column reserved_bytes to revision;
update storage_write_budget set revision = 0 where singleton = 1;

alter table storage_locations rename column bucket_charged_bytes to charged_bytes;
alter table storage_locations add column pending_bytes bigint not null default 0
    check (pending_bytes between 0 and charged_bytes);

-- Keep all historical charges, including released and abandoned writes.
-- Only a complete stage (state 2 or 3) has proven allocation on disk.
with charges as (
    select location_id, sum(greatest(bytes, 4096)) as charged,
           sum(case when state < 2 then greatest(bytes, 4096) else 0 end) as pending
    from storage_writes group by location_id
)
update storage_locations set charged_bytes = charges.charged, pending_bytes = charges.pending
from charges where storage_locations.id = charges.location_id;
