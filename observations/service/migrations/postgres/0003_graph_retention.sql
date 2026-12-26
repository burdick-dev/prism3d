-- One monotonic visibility boundary per binding, even before the first
-- sample. A null pair permanently closes the graph for this revision.
create table graph_retention (
    resource_kind text not null check (resource_kind in ('machine', 'place')),
    resource_id uuid not null,
    revision uuid not null,
    source uuid not null,
    generation uuid not null,
    device uuid not null,
    capability text not null check (capability in ('temperature','humidity','fan','power','energy')),
    channel uuid not null,
    keep_seconds bigint,
    keep_nanos integer check (keep_nanos between 0 and 1999999999),
    check ((keep_seconds is null) = (keep_nanos is null)),
    primary key (resource_kind, resource_id, revision, source, generation, device, capability, channel)
);
