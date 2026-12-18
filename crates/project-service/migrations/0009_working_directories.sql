-- Increment in the same transaction as the authoritative change. A missing
-- or older publication is retryable, never evidence that a revision was lost.
-- Existing projects start pending at generation 1. Only new imports start
-- at zero, so their first commit can capture the current folder defaults.
alter table projects
    add column working_generation bigint not null default 1,
    add column support_folders jsonb not null default '{}';
alter table projects alter column working_generation set default 0;

-- The exact server-generated document is also the baseline for future edits.
-- A new location binding needs its own publication, even after moving back.
create table project_working_directories (
    project_id uuid primary key references projects(id),
    location_revision uuid not null,
    generation bigint not null check (generation > 0),
    manifest bytea not null check (octet_length(manifest) between 1 and 4194304)
);

-- A name is not free when it drops out of project.json: an external editor
-- may still be using the old copy. Reserve it across moves and later saves.
create table project_working_paths (
    project_id uuid not null references projects(id),
    path text not null,
    revision_id uuid not null references project_file_revisions(id),
    copied_to uuid,
    size bigint,
    sha256 text,
    check (num_nonnulls(copied_to, size, sha256) in (0, 3)),
    primary key (project_id, path)
);
