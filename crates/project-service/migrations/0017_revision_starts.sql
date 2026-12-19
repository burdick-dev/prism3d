-- The origin of a new history is not an edit parent or a live input.
-- Only project members with separate source access can resolve this link.
alter table project_file_revisions
    add column source_revision_id uuid references project_file_revisions(id),
    add check (source_revision_id is distinct from id),
    add check ((origin = 'revision') = (source_revision_id is not null)),
    drop constraint project_revision_provenance,
    add constraint project_revision_provenance check (
        (origin = 'external' and original is not null and saved_by is null
            and num_nonnulls(reviewed_by,captured_by) = 1 and save_id is null
            and (captured_by is null or parent_revision_id is not null))
        or (saved_by is not null and reviewed_by is null and captured_by is null and (
            (origin = 'manual_import' and source_url is not null and manifest is not null
                and parent_revision_id is null and save_id is null)
            or (origin in ('own_design','attributed_import','revision') and original is not null
                and parent_revision_id is null and save_id is null)
            or (origin in ('local_upload','parent') and original is not null and save_id is not null
                and (origin = 'parent') = (parent_revision_id is not null))
        ))
    );
create index project_revision_sources on project_file_revisions(source_revision_id)
    where source_revision_id is not null;
-- Late input checks walk from an ancestor to its dependents. Input links
-- already have the reverse index from migration 8.
create index project_revision_children on project_file_revisions(parent_revision_id)
    where parent_revision_id is not null;

-- Credit and use checks must walk the same set of local dependencies.
create view project_revision_edges as
    select id as child, parent_revision_id as source
    from project_file_revisions where parent_revision_id is not null
    union all
    select revision_id, input_revision_id from project_revision_inputs;
