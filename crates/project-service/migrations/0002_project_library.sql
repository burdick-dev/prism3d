create table projects (
    id uuid primary key,
    title text not null check (title <> ''),
    created_at timestamptz not null default now()
);

-- Profile IDs come from the bundled session check, not a foreign service's tables.
create table project_members (
    project_id uuid not null references projects(id),
    profile_id uuid not null,
    access text not null check (access in ('read', 'write')),
    primary key (profile_id, project_id)
);

create table project_models (
    id uuid primary key,
    project_id uuid not null references projects(id)
);

create table project_files (
    id uuid primary key,
    model_id uuid not null references project_models(id),
    kind text not null check (kind in ('source', 'exchange', 'mesh', 'print', 'sliced')),
    file_name text not null
);

create table project_file_revisions (
    id uuid primary key,
    file_id uuid not null references project_files(id),
    saved_by uuid not null,
    saved_at timestamptz not null default now(),
    origin text not null check (origin = 'manual_import'),
    source_url text not null,
    creator text,
    license text,
    manifest jsonb not null,
    manifest_sha256 bytea not null check (octet_length(manifest_sha256) = 32)
);

-- The receipt points at the exact original revision, not a mutable latest file.
create table project_imports (
    profile_id uuid not null,
    import_id uuid not null,
    revision_id uuid not null unique references project_file_revisions(id),
    primary key (profile_id, import_id)
);

create view project_library as
select p.id, p.title, p.created_at, f.file_name, r.id as revision_id,
       r.source_url, r.creator, r.license, r.manifest, r.manifest_sha256,
       member.profile_id, receipt.profile_id as importing_profile_id, receipt.import_id
from project_imports receipt
join project_file_revisions r on r.id = receipt.revision_id
join project_files f on f.id = r.file_id
join project_models m on m.id = f.model_id
join projects p on p.id = m.project_id
join project_members member on member.project_id = p.id;
