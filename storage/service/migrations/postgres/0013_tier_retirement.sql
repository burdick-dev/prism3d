-- A switch is not evidence that either file was removed. Preserve the
-- original publication, its backing and the transfer for exact retries.
-- 0 retained, 1 verified removal in progress, 2 removed and credited.
alter table storage_transfers add column source_reclaim smallint not null default 0
    check (source_reclaim between 0 and 2);
alter table storage_transfers add column backing_reclaim smallint not null default 0
    check (backing_reclaim = 0 or (backing_reclaim in (1, 2) and source_reclaim = 2));
