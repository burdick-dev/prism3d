-- An assignment, not an observation-time interval or reader, owns the receipts.
create table dryer_streams (
    id uuid primary key,
    source uuid not null,
    generation uuid not null,
    place uuid not null,
    power_revision uuid not null,
    power_device uuid not null,
    power_channel uuid not null,
    energy_revision uuid,
    energy_device uuid,
    energy_channel uuid,
    tail bigint not null check (tail > 0),
    replay_floor bigint not null default 0 check (replay_floor between 0 and tail),
    foreign key (source, generation) references observation_sources(source, generation),
    check ((energy_revision is null) = (energy_device is null)
       and (energy_revision is null) = (energy_channel is null)),
    unique (source, generation, place, power_revision, power_device, power_channel,
            energy_revision, energy_device, energy_channel)
);
-- NULLs in the composite key are distinct, so enforce power-only identity too.
create unique index dryer_power_only on dryer_streams
    (source, generation, place, power_revision, power_device, power_channel)
    where energy_revision is null;

-- NULL watts is an explicit outage. NULL kWh means no usable counter in this
-- projection, independent of whether a meter was assigned.
create table dryer_inputs (
    stream_id uuid not null references dryer_streams(id),
    position bigint not null check (position > 0),
    input_id uuid not null,
    version integer not null check (version between 1 and 65535),
    observed_seconds bigint not null,
    nanos integer not null check (nanos between 0 and 1999999999),
    watts double precision check (watts >= 0 and watts < 'Infinity'::double precision),
    kwh double precision check (kwh >= 0 and kwh < 'Infinity'::double precision),
    primary key (stream_id, position),
    unique (stream_id, input_id)
);
