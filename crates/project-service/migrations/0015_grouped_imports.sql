-- One project_imports row identifies the Library cover, not each upload.
-- A grouped receipt also covers later additions to an existing project.
create table project_grouped_imports (
    profile_id uuid not null,
    import_id uuid not null,
    project_id uuid not null references projects(id),
    intent_sha256 bytea not null check (octet_length(intent_sha256) = 32),
    entries jsonb not null check (jsonb_array_length(entries) between 1 and 32),
    primary key (profile_id, import_id)
);
