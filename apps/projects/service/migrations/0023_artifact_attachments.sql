-- A deliberate copy is a new local upload history. Keep the private source
-- separate from the attribution that travels with exported project files.
alter table project_artifacts add unique (profile_id, id);
alter table project_file_revisions
    add column source_artifact_id uuid,
    add foreign key (saved_by, source_artifact_id) references project_artifacts(profile_id, id),
    add check (source_artifact_id is null or
        (origin = 'local_upload' and saved_by is not null and parent_revision_id is null));
create index project_artifact_sources on project_file_revisions(source_artifact_id)
    where source_artifact_id is not null;
