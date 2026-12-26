-- One monotonic visibility boundary per binding, even before the first
-- sample. A null pair permanently closes the graph for this revision.
create table graph_retention (
    resource_kind text not null check (resource_kind in ('machine', 'place')),
    resource_id blob not null check (length(resource_id) = 16),
    revision blob not null check (length(revision) = 16),
    source blob not null check (length(source) = 16),
    generation blob not null check (length(generation) = 16),
    device blob not null check (length(device) = 16),
    capability text not null check (capability in ('temperature','humidity','fan','power','energy')),
    channel blob not null check (length(channel) = 16),
    keep_seconds integer,
    keep_nanos integer check (keep_nanos between 0 and 1999999999),
    check ((keep_seconds is null) = (keep_nanos is null)),
    primary key (resource_kind, resource_id, revision, source, generation, device, capability, channel)
) strict, without rowid;
