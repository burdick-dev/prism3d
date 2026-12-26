create table observation_owner (
    singleton integer primary key check (singleton = 1),
    installation uuid not null,
    timeline uuid not null
);

create table observation_sources (
    source uuid not null,
    generation uuid not null,
    active boolean not null,
    primary key (source, generation)
);
create unique index observation_current on observation_sources(source) where active;

create table observation_series (
    id uuid primary key,
    source uuid not null,
    generation uuid not null,
    device uuid not null,
    capability text not null check (capability in ('temperature','humidity','fan','power','energy')),
    channel uuid not null,
    tail bigint not null check (tail > 0),
    replay_floor bigint not null default 0 check (replay_floor between 0 and tail),
    foreign key (source, generation) references observation_sources(source, generation),
    unique (source, generation, device, capability, channel)
);

-- A timestamptz alone would round away the sub-microsecond part of a retry.
create table observations (
    series_id uuid not null references observation_series(id),
    position bigint not null check (position > 0),
    observation_id uuid not null,
    observed_seconds bigint not null,
    nanos integer not null check (nanos between 0 and 1999999999),
    quality text not null check (quality in ('measured','estimated','unavailable')),
    value double precision,
    target double precision,
    primary key (series_id, position),
    unique (series_id, observation_id),
    check ((quality = 'unavailable') = (value is null)),
    check (value is not null or target is null)
);
create index observation_time on observations(series_id, observed_seconds, nanos, position);
