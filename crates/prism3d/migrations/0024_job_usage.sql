-- What a job used at each AMS position and external holder (#12, ADR 0010). The printer service
-- is the only writer; the filament service reads it to take the grams off the spool that was there
-- and to list the job in that spool's Recent prints. It names no spool: only the filament service
-- knows spools, so `job_events.filament_used` stays unused.
--
-- A row is kept for each position that held a Bambu RFID spool when the job started, so the
-- percent left at the start survives a restart, and for each position the printer says feeds the
-- job. `fed` marks the positions the job used: the printer's filament mapping names it, or its
-- percent left dropped. Removing the job removes its rows.

create table job_usage (
    job_id uuid not null references jobs (id) on delete cascade,
    printer_id uuid references printers (id) on delete set null,
    -- As `printer_positions` keys them: `ams:<unit id>`, `external` or `external:<key>`.
    holder text not null,
    unit_id integer,
    unit_serial text,
    position integer not null check (position > 0),
    -- The RFID tag read in the position when the job started.
    tag_kind text,
    tag text,
    -- The AMS's percent left, from 1 to 100, when the job started and when last read. Only for a
    -- tagged spool the AMS reports a percent for.
    percent_at_start double precision check (percent_at_start between 0 and 100),
    percent_now double precision check (percent_now between 0 and 100),
    fed boolean not null default false,
    -- What the slicer planned to use from this position, from the job's 3MF, when known.
    slicer_grams double precision check (slicer_grams >= 0),
    -- The job's progress, from 0 to 1, when last read, for "failed at 40%".
    progress double precision check (progress between 0 and 1),
    updated_at timestamptz not null default now(),
    primary key (job_id, holder, position),
    check ((tag_kind is null) = (tag is null)),
    check ((percent_at_start is null) = (percent_now is null))
);
