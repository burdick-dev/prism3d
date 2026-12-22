-- Keep a device's selections together, but allow a second device to supply other roles.
alter table place_climate_bindings
    drop constraint place_climate_bindings_pkey,
    drop constraint place_climate_bindings_check,
    add column power text,
    add column energy text,
    add primary key (place_id, device_id),
    add unique (place_id, revision),
    add check (num_nonnulls(humidity, temperature, power, energy) > 0);

create unique index place_humidity on place_climate_bindings (place_id) where humidity is not null;
create unique index place_temperature on place_climate_bindings (place_id) where temperature is not null;
create unique index place_power on place_climate_bindings (place_id) where power is not null;
create unique index place_energy on place_climate_bindings (place_id) where energy is not null;

create table place_sensor_observations (
    place_id uuid not null references places (id) on delete cascade,
    revision uuid not null,
    role text not null,
    entity_id text not null,
    source_id uuid not null,
    value double precision,
    unit text,
    observed_at timestamptz not null default clock_timestamp(),
    primary key (place_id, role)
);

-- A reading belongs to exactly the revision observed, not the next device in that role.
create function forget_place_sensor_observations() returns trigger
language plpgsql as $$
begin
    delete from place_sensor_observations
        where place_id = old.place_id and revision = old.revision;
    return null;
end
$$;

create trigger forget_place_sensor_observations
    after update or delete on place_climate_bindings
    for each row execute function forget_place_sensor_observations();
