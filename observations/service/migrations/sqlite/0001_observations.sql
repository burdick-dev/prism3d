-- SQLx binds UUIDs as 16-byte blobs. Only a fresh installation initializes this row.
create table observation_owner (
    singleton integer primary key check (singleton = 1),
    installation blob not null check (length(installation) = 16),
    timeline blob not null check (length(timeline) = 16)
) strict;

-- Retire, never recycle, a source generation.
create table observation_sources (
    source blob not null check (length(source) = 16),
    generation blob not null check (length(generation) = 16),
    active integer not null check (active in (0, 1)),
    primary key (source, generation)
) strict, without rowid;
create unique index observation_current on observation_sources(source) where active = 1;

create table observation_series (
    id blob not null primary key check (length(id) = 16),
    source blob not null,
    generation blob not null,
    device blob not null check (length(device) = 16),
    capability text not null check (capability in ('temperature','humidity','fan','power','energy')),
    channel blob not null check (length(channel) = 16),
    tail integer not null check (tail > 0),
    replay_floor integer not null default 0 check (replay_floor between 0 and tail),
    foreign key (source, generation) references observation_sources(source, generation),
    unique (source, generation, device, capability, channel)
) strict, without rowid;

-- Use the same lossless UTC (seconds, nanoseconds) pair on both engines.
-- Chrono encodes leap seconds as fractional nanoseconds above one billion.
create table observations (
    series_id blob not null references observation_series(id),
    position integer not null check (position > 0),
    observation_id blob not null check (length(observation_id) = 16),
    observed_seconds integer not null,
    nanos integer not null check (nanos between 0 and 1999999999),
    quality text not null check (quality in ('measured','estimated','unavailable')),
    value real,
    target real,
    primary key (series_id, position),
    unique (series_id, observation_id),
    check ((quality = 'unavailable') = (value is null)),
    check (value is not null or target is null)
) strict, without rowid;
create index observation_time on observations(series_id, observed_seconds, nanos, position);
