-- 0 retained, 1 verified removal in progress, 2 durably removed and credited.
-- A historical release is not evidence that any bytes have already gone.
alter table storage_writes add column reclaim smallint not null default 0
    check (reclaim = 0 or (reclaim in (1, 2) and release_id is not null));
