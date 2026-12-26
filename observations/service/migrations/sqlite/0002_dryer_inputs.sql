-- An assignment, not an observation-time interval or reader, owns the receipts.
create table dryer_streams (
    id blob not null primary key check (length(id) = 16),
    source blob not null,
    generation blob not null,
    place blob not null check (length(place) = 16),
    power_revision blob not null check (length(power_revision) = 16),
    power_device blob not null check (length(power_device) = 16),
    power_channel blob not null check (length(power_channel) = 16),
    energy_revision blob check (length(energy_revision) = 16),
    energy_device blob check (length(energy_device) = 16),
    energy_channel blob check (length(energy_channel) = 16),
    tail integer not null check (tail > 0),
    replay_floor integer not null default 0 check (replay_floor between 0 and tail),
    foreign key (source, generation) references observation_sources(source, generation),
    check ((energy_revision is null) = (energy_device is null)
       and (energy_revision is null) = (energy_channel is null)),
    unique (source, generation, place, power_revision, power_device, power_channel,
            energy_revision, energy_device, energy_channel)
) strict, without rowid;
create unique index dryer_power_only on dryer_streams
    (source, generation, place, power_revision, power_device, power_channel)
    where energy_revision is null;

-- Keep the same lossless time pair and explicit null semantics as PostgreSQL.
create table dryer_inputs (
    stream_id blob not null references dryer_streams(id),
    position integer not null check (position > 0),
    input_id blob not null check (length(input_id) = 16),
    version integer not null check (version between 1 and 65535),
    observed_seconds integer not null,
    nanos integer not null check (nanos between 0 and 1999999999),
    watts real check (watts between 0 and 1.7976931348623157e308),
    kwh real check (kwh between 0 and 1.7976931348623157e308),
    primary key (stream_id, position),
    unique (stream_id, input_id)
) strict, without rowid;
