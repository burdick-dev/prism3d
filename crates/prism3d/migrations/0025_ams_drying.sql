-- Drying runs an AMS reports (#12, ADR 0010). The printer service is the only writer; the filament
-- service reads them and records a drying entry for each spool that was dried. They name no spool:
-- only the filament service knows spools.
--
-- A run starts when the AMS reports drying and ends when it reports it stopped, whatever a job or
-- the printer's state does. `temperature_celsius` is the temperature it was set to.

create table ams_drying_runs (
    id uuid primary key,
    printer_id uuid references printers (id) on delete set null,
    -- As `printer_positions` keys it: `ams:<unit id>`.
    holder text not null,
    unit_id integer,
    unit_serial text,
    -- As the printer names the unit, such as "AMS 3H".
    unit_name text not null,
    started_at timestamptz not null,
    ended_at timestamptz,
    temperature_celsius integer check (temperature_celsius > 0),
    updated_at timestamptz not null default now(),
    check (ended_at is null or ended_at >= started_at)
);

-- One run going on in each AMS at a time.
create unique index ams_drying_runs_open on ams_drying_runs (printer_id, holder)
    where ended_at is null;

-- What was in each position the run dries, and when. A spool taken out mid-run is there until it
-- was reported gone, and one put in mid-run from when it was reported. `present_until` is null
-- while it is still there and the run goes on.
create table ams_drying_spots (
    id uuid primary key,
    run_id uuid not null references ams_drying_runs (id) on delete cascade,
    position integer not null check (position > 0),
    present_from timestamptz not null,
    present_until timestamptz,
    -- The RFID tag read in the position, when there was one.
    tag_kind text,
    tag text,
    -- What the printer reported there, so a spool without a tag swapped for another is told apart.
    material text,
    color text,
    -- The temperature the run was set to when this spool's time ended; null while it is there.
    -- Kept here because the run can go on at another temperature after the spool leaves.
    temperature_celsius integer check (temperature_celsius > 0),
    check (present_until is null or present_until >= present_from),
    check ((tag_kind is null) = (tag is null))
);

create index ams_drying_spots_run on ams_drying_spots (run_id);
