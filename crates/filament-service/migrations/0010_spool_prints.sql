-- The prints each spool fed, and the grams taken off it for each (#12). The printer service records
-- what a job used at each AMS position and external holder in `job_usage`; this service finds the
-- spool that was there and keeps the print here. `job_events.filament_used` would need the printer
-- service to name a spool, which only this service knows, so it stays unused (ADR 0010, ADR 0015).
--
-- One row for each job and spot, written when this service first sees the job's record there; the
-- spool it names then stays. `job_id` is the printer service's job, stored without a foreign key
-- (ADR 0015).

create table spool_prints (
    job_id uuid not null,
    -- The spot, as `job_usage` keys it.
    holder text not null,
    position integer not null check (position > 0),
    -- The spool that was there when the job was first seen; null when no spool of yours was.
    spool_id uuid references spools (id) on delete cascade,
    -- What the print used from the spool, as Recent prints shows it. Null is not measured: a spool
    -- without a percent, before its print finished or when it did not.
    grams numeric(12, 3) check (grams >= 0),
    -- What was actually taken off the spool for it. Less than `grams` when the spool's weight
    -- reached 0 first, so a later correction never gives back what was never taken.
    taken numeric(12, 3) not null default 0 check (taken >= 0),
    -- When the job's record was last applied, as `job_usage.updated_at`; a newer record, such as
    -- the slicer's grams read after the job ended, is applied again.
    usage_at timestamptz,
    -- True once the job has ended.
    settled boolean not null default false,
    created_at timestamptz not null default now(),
    primary key (job_id, holder, position)
);

create index spool_prints_spool on spool_prints (spool_id);
