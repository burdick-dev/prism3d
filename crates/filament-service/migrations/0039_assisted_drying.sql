-- An assisted run has a plan, but need not have any power observations.
-- Keep the same session id through detection, completion and correction.
alter table dryer_sessions
    alter column meter_revision drop not null,
    alter column detected_start drop not null,
    alter column last_reading drop not null,
    alter column peak_watts drop not null,
    add column target_temperature_celsius integer check (target_temperature_celsius between 1 and 150),
    add column target_seconds bigint check (target_seconds between 1 and 604800),
    add column peak_temperature_celsius float8,
    add column power_interrupted boolean not null default false,
    add column active boolean not null default false,
    add check ((target_seconds is null) = (target_temperature_celsius is null)),
    add check (target_seconds is not null or detected_start is not null),
    add check (not active or (target_seconds is not null and reason is null)),
    -- 0038 allowed an unknown finish only for an interrupted detection.
    drop constraint dryer_sessions_check1,
    add constraint dryer_session_finish check (
        (ended_at is null) = (active or reason is not distinct from 'interrupted')
    );
create unique index one_assisted_session on dryer_sessions(place_id) where active;

-- A selection is explicit, not a stock move. Track subsequent departures
-- and returns of selected rolls only. On completion, drying_entries take
-- over as the single source of each spool's participation.
create table assisted_visits (
    session_id uuid not null references dryer_sessions(id) on delete cascade,
    spool_id uuid not null references spools(id),
    arrived_at timestamptz not null,
    left_at timestamptz
);
create index assisted_participants on assisted_visits(session_id, spool_id);
create unique index one_assisted_visit on assisted_visits(spool_id) where left_at is null;

create function leave_assisted_dryer() returns trigger language plpgsql as $$
begin
    update assisted_visits v set left_at = clock_timestamp()
        from dryer_sessions d where d.id = v.session_id and v.spool_id = new.id
        and v.left_at is null and (new.place_id is distinct from d.place_id or new.archived_at is not null);
    return null;
end
$$;
create trigger assisted_departure after update of place_id, archived_at on spools
    for each row when ((old.place_id, old.archived_at) is distinct from (new.place_id, new.archived_at))
    execute function leave_assisted_dryer();

create function return_to_assisted_dryer() returns trigger language plpgsql as $$
begin
    insert into assisted_visits(session_id, spool_id, arrived_at)
        select id, new.id, clock_timestamp() from dryer_sessions d
        where d.active and d.place_id = new.place_id
          and exists (select from assisted_visits where session_id = d.id and spool_id = new.id)
        for key share of d
        on conflict do nothing;
    return null;
end
$$;
create trigger assisted_return after update of place_id, archived_at on spools
    for each row when (new.place_id is not null and new.archived_at is null)
    execute function return_to_assisted_dryer();

-- Keep timestamps until the end is known: standby is confirmed later
-- than the actual boundary. A peak from that delay must not enter history.
create table assisted_temperatures (
    session_id uuid not null references dryer_sessions(id) on delete cascade,
    observed_at timestamptz not null,
    celsius float8 not null,
    primary key (session_id, observed_at)
);
create index assisted_peaks on assisted_temperatures(session_id, celsius desc);

create view dryer_temperatures as
    select b.place_id, b.revision, b.source_id, b.temperature
    from place_climate_bindings b
    join home_assistant_source h on h.source_id = b.source_id and h.url = b.source
    where b.temperature is not null;

create function measured_celsius(value float8, unit text) returns float8
language sql immutable strict as $$
    select case unit
        when '°F' then (value - 32) / 1.8
        when 'K' then value - 273.15
        when '°C' then value end;
$$;

-- Only record new highs. The first occurrence of each peak is sufficient
-- to recover the maximum up to any subsequently chosen finish time.
create function previous_peak(session uuid, at_time timestamptz) returns float8
language sql stable as $$
    select max(celsius) from assisted_temperatures
    where session_id = session and observed_at <= at_time;
$$;

create function sample_assisted_temperature() returns trigger language plpgsql as $$
declare
    reading float8 := measured_celsius(new.value, new.unit);
begin
    insert into assisted_temperatures(session_id, observed_at, celsius)
        select d.id, new.observed_at, reading
        from dryer_sessions d join dryer_temperatures b using (place_id)
        where d.active and d.place_id = new.place_id and new.observed_at >= d.started_at
          and (b.revision, b.source_id, b.temperature) = (new.revision, new.source_id, new.entity_id)
          and reading > coalesce(previous_peak(d.id, new.observed_at), '-Infinity'::float8)
        for key share of d
        on conflict do nothing;
    return null;
end
$$;
create trigger assisted_temperature after insert or update on place_sensor_observations
    for each row when (new.role = 'temperature' and new.value is not null and new.unit in ('°C', '°F', 'K'))
    execute function sample_assisted_temperature();
create function announce_assisted_temperature() returns trigger language plpgsql as $$
begin
    perform notify_filament_change('places', changed_place_code(place_id))
        from dryer_sessions where id = new.session_id;
    return null;
end
$$;
create trigger assisted_temperature_changed after insert on assisted_temperatures
    for each row execute function announce_assisted_temperature();
