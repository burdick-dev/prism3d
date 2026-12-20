-- A private upload is its own receipt, not a Library file or a print request.
create table project_artifacts (
    id uuid primary key default gen_random_uuid(),
    profile_id uuid not null,
    upload_id uuid not null,
    unique (profile_id, upload_id),
    created_at timestamptz not null default now(),
    location_id uuid not null references project_storage_locations(id),
    origin text not null default 'device' check (origin = 'device'),
    scope text not null default 'private' check (scope = 'private'),
    kind text not null check (kind in ('gcode', 'sliced_3mf')),
    original jsonb not null check ((
        jsonb_typeof(original->'file_name') = 'string'
        and length(original->>'file_name') > 0
        and jsonb_typeof(original->'size') = 'number'
        and (original->>'size')::bigint > 0
        and original->>'sha256' ~ '^[0-9a-f]{64}$'
    ) is true),
    plates jsonb not null check (jsonb_array_length(plates) > 0),
    manifest jsonb,
    manifest_sha256 bytea,
    check ((kind = 'sliced_3mf') = (manifest is not null)),
    check ((manifest is null) = (manifest_sha256 is null)),
    check (octet_length(manifest_sha256) = 32)
);
create index project_artifacts_location on project_artifacts(location_id);

-- Use the same reachability rule for settings, removal and startup rebinding.
create view project_location_references as
    select location_id from projects
    union all
    select location_id from project_artifacts;
