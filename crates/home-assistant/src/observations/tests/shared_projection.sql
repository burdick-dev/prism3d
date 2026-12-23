create view home_assistant_source as
    select url, source_id from home_assistant_connection;

create table places (
    id uuid primary key,
    kind text not null,
    name text not null
);

create table place_climate_bindings (
    place_id uuid primary key references places(id) on delete cascade,
    device_id text not null,
    device_name text not null,
    revision uuid not null,
    source text not null,
    source_id uuid not null,
    humidity text,
    temperature text,
    power text,
    energy text
);

create table place_sensor_observations (
    place_id uuid not null references places(id) on delete cascade,
    revision uuid not null,
    role text not null,
    entity_id text not null,
    source_id uuid not null,
    value double precision,
    unit text,
    observed_at timestamptz not null default clock_timestamp(),
    primary key (place_id, role)
);
