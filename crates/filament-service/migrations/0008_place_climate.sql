-- Climate bindings are placement records, not Home Assistant credentials or readings (#8).
create table place_climate_bindings (
    place_id uuid primary key references places (id) on delete cascade,
    revision uuid not null,
    device_id text not null,
    device_name text not null,
    source text not null,
    source_id uuid not null,
    humidity text,
    temperature text,
    check (humidity is not null or temperature is not null)
);
