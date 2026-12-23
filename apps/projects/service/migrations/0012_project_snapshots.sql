-- Freeze mutable organization and attribution, not storage bindings or blobs.
create table project_snapshots (
    id uuid primary key default gen_random_uuid(),
    project_id uuid not null references projects(id),
    generation bigint not null check (generation > 0),
    created_by uuid not null,
    created_at timestamptz not null default clock_timestamp(),
    request_id uuid not null,
    name text not null check (length(name) between 1 and 100),
    description text check (length(description) between 1 and 2000),
    created_as_release boolean not null,
    released_by uuid,
    title text not null,
    source_url text not null,
    creator text,
    license text,
    unique (project_id, id),
    unique (project_id, created_by, request_id)
);
create unique index project_snapshot_name on project_snapshots(project_id, lower(name));

create table project_snapshot_models (
    snapshot_id uuid not null,
    project_id uuid not null,
    model_id uuid not null,
    name text not null,
    primary key (snapshot_id, model_id),
    foreign key (project_id, snapshot_id) references project_snapshots(project_id, id),
    foreign key (project_id, model_id) references project_models(project_id, id)
);

-- Revisions and existing derivations are immutable. A derivation can also
-- be recorded *after* the save; never follow one added after capture.
create table project_snapshot_entries (
    snapshot_id uuid not null,
    project_id uuid not null,
    file_id uuid not null,
    model_id uuid,
    revision_id uuid not null,
    selected boolean not null,
    derivation_id uuid check (derivation_id = revision_id),
    primary key (snapshot_id, revision_id),
    foreign key (project_id, snapshot_id) references project_snapshots(project_id, id),
    foreign key (snapshot_id, model_id) references project_snapshot_models(snapshot_id, model_id),
    foreign key (project_id, file_id) references project_files(project_id, id),
    foreign key (file_id, revision_id) references project_file_revisions(file_id, id),
    foreign key (project_id, derivation_id) references project_derivations(project_id, revision_id)
);
create unique index snapshot_selection on project_snapshot_entries(snapshot_id, file_id) where selected;
create index snapshot_protection on project_snapshot_entries(project_id, revision_id);

create view project_snapshot_summaries as
select s.id, s.project_id, s.name, s.description, s.created_by,
       to_char(s.created_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') as created_at,
       s.generation, s.released_by is not null as release,
       (select count(*) from project_snapshot_entries e where e.snapshot_id=s.id and selected) as file_count
from project_snapshots s;

create table project_snapshot_restores (
    source_project_id uuid not null,
    snapshot_id uuid not null,
    location_revision uuid not null,
    restored_by uuid not null,
    request_id uuid not null,
    title text not null,
    project_id uuid not null unique references projects(id),
    primary key (source_project_id, restored_by, request_id),
    foreign key (source_project_id, snapshot_id) references project_snapshots(project_id, id)
);
