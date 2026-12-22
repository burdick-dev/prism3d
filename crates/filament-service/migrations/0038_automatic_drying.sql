-- Only opted-in dryers collect samples. Filament consumes them in the same
-- transaction that advances the detector and writes the participating spools.
create table dryer_settings (
    place_id uuid primary key references places(id) on delete cascade,
    enabled_at timestamptz not null default clock_timestamp(),
    start_watts float8 not null,
    standby_watts float8 not null,
    start_seconds integer not null check (start_seconds between 1 and 86400),
    stop_seconds integer not null check (stop_seconds between 1 and 86400),
    detector jsonb not null,
    tracking boolean not null default false,
    check (standby_watts >= 0 and start_watts > standby_watts and start_watts <= 100000)
);
create trigger dryer_settings_changed after insert or update of enabled_at or delete on dryer_settings
    for each row execute function place_part_changed();
create trigger dryer_tracking_changed after update of detector on dryer_settings
    for each row when (new.tracking or old.tracking) execute function place_part_changed();

create table dryer_samples (
    seq bigint generated always as identity primary key,
    place_id uuid not null references dryer_settings(place_id) on delete cascade,
    at timestamptz not null,
    meter uuid not null,
    watts float8,
    energy_meter uuid,
    kwh float8
);
create index dryer_samples_time on dryer_samples(place_id, at, seq);

-- The service and the capture trigger must agree on the current meter.
create view dryer_meters as
    select b.place_id, b.source_id, b.revision, b.power, b.device_name
    from place_climate_bindings b
    join home_assistant_source h on h.source_id = b.source_id and h.url = b.source
    where b.power is not null;

create view dryer_energy as
    select o.place_id, o.source_id, o.revision, o.value, o.observed_at
    from place_sensor_observations o
    join place_climate_bindings c using (place_id, revision, source_id)
    where o.role = 'energy' and o.entity_id = c.energy and o.unit = 'kWh' and o.value >= 0;

-- AFTER sees both measurements of the subscription's multi-row upsert.
-- Never bridge an unavailable snapshot, even if a reconnect replaces it
-- before the service next wakes. Do not treat a different role as power.
create function capture_dryer_sample() returns trigger language plpgsql as $$
begin
    insert into dryer_samples(place_id, at, meter, watts, energy_meter, kwh)
    select d.place_id, new.observed_at, b.revision,
           case when new.unit = 'W' and new.value >= 0 then new.value end,
           e.revision, e.value
    from dryer_settings d
    join dryer_meters b using (place_id)
    left join dryer_energy e on (e.place_id, e.source_id) = (d.place_id, b.source_id)
         and abs(extract(epoch from e.observed_at - new.observed_at)) < 1
    where d.place_id = new.place_id and new.observed_at >= d.enabled_at
      and (b.revision, b.source_id, b.power) = (new.revision, new.source_id, new.entity_id)
    for key share of d;
    return null;
end
$$;
create trigger capture_dryer_sample after insert or update on place_sensor_observations
    for each row when (new.role = 'power') execute function capture_dryer_sample();

-- Track actual moves independently of the sample rate, including during
-- confirmation windows. Closed visits are pruned once no run can use them.
create table dryer_visits (
    place_id uuid not null references dryer_settings(place_id) on delete cascade,
    spool_id uuid not null references spools(id) on delete cascade,
    arrived_at timestamptz not null default clock_timestamp(),
    left_at timestamptz
);
create unique index dryer_occupant on dryer_visits(place_id, spool_id) where left_at is null;

-- Enabling a dryer and moving stock into it use the same membership rule.
create view dryer_contents as
    select d.place_id, s.id as spool_id
    from dryer_settings d join spools s using (place_id)
    where s.archived_at is null and not s.on_order;

create function track_dryer_visit() returns trigger language plpgsql as $$
declare
    moved_at timestamptz := clock_timestamp();
begin
    update dryer_visits set left_at = moved_at
        where (place_id, spool_id) = (old.place_id, new.id) and left_at is null;
    insert into dryer_visits(place_id, spool_id, arrived_at)
        select place_id, spool_id, moved_at from dryer_contents where spool_id = new.id;
    return null;
end
$$;
create trigger start_dryer_visit after insert on spools
    for each row when (new.place_id is not null) execute function track_dryer_visit();
create trigger track_dryer_visit after update of place_id, archived_at, on_order on spools
    for each row when ((old.place_id, old.archived_at, old.on_order)
                       is distinct from (new.place_id, new.archived_at, new.on_order))
    execute function track_dryer_visit();

-- An interrupted run has no known end. Its suggested participants do not
-- become inventory history unless a person supplies the missing interval.
create table dryer_sessions (
    id uuid primary key,
    place_id uuid not null references places(id),
    -- Historical provenance survives unlinking or replacing the power meter.
    meter_revision uuid not null,
    revision uuid not null default gen_random_uuid(),
    detected_start timestamptz not null,
    detected_end timestamptz,
    last_reading timestamptz not null,
    started_at timestamptz not null,
    ended_at timestamptz,
    peak_watts float8 not null,
    energy_kwh float8,
    corrected boolean not null default false,
    reason text check (reason in ('unassigned', 'interrupted')),
    suggestions jsonb not null default '[]',
    check (ended_at > started_at),
    check ((ended_at is null) = (reason is not distinct from 'interrupted'))
);
create index dryer_sessions_place on dryer_sessions(place_id, started_at desc);
alter table drying_entries
    add column automatic_session_id uuid references dryer_sessions(id) on delete cascade,
    add column automatic_end timestamptz,
    add check ((automatic_session_id is null) = (automatic_end is null)),
    add check (automatic_session_id is null or (ams_spot_id is null and temperature_celsius is null));
create index automatic_entries on drying_entries(automatic_session_id)
    where automatic_session_id is not null;
create trigger dryer_sessions_changed after insert or update or delete on dryer_sessions
    for each row execute function place_part_changed();
