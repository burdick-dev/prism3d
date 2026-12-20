-- Reference IDs come from the trusted workflow. There is no dependency on
-- printer tables, and a storage hold is not a request to start a machine.
create type project_hold_state as enum ('pending','live','uncertain','released','printed');
create table project_production_references (
    id uuid primary key,
    profile_id uuid not null,
    project_id uuid references projects(id),
    revision_id uuid references project_file_revisions(id),
    artifact_id uuid,
    foreign key (profile_id, artifact_id) references project_artifacts(profile_id, id),
    check (num_nonnulls(revision_id, artifact_id) = 1),
    check ((project_id is null) = (revision_id is null)),
    state project_hold_state not null default 'pending',
    created_at timestamptz not null default clock_timestamp(),
    changed_at timestamptz not null default clock_timestamp()
);
create index project_held_revisions on project_production_references(project_id, revision_id)
    where state <> 'released' and revision_id is not null;
create index project_held_artifacts on project_production_references(artifact_id)
    where state <> 'released' and artifact_id is not null;

alter table project_artifacts add column pinned boolean not null default false;
