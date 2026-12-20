create table discover_searxng (
    profile_id uuid primary key,
    engines text[] not null,
    revision uuid not null
);
