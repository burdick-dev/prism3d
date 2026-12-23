-- Sparse overrides live with their scope; a move changes the inherited
-- location rules, not the project's choices. No revision bytes are evicted.
alter table project_storage_settings add column revision_rules jsonb not null default '{}';
alter table project_storage_locations add column revision_rules jsonb not null default '{}';
alter table projects add column revision_rules jsonb not null default '{}';

-- A policy capture has a triggering writer but no human reviewer or author.
alter table project_file_revisions
    add column captured_by uuid,
    add column pinned boolean not null default false,
    drop constraint project_revision_provenance,
    add constraint project_revision_provenance check (
        (origin = 'external' and original is not null and saved_by is null
            and num_nonnulls(reviewed_by,captured_by) = 1 and save_id is null
            and (captured_by is null or parent_revision_id is not null))
        or (saved_by is not null and reviewed_by is null and captured_by is null and (
            (origin = 'manual_import' and source_url is not null and manifest is not null
                and parent_revision_id is null and save_id is null)
            or (origin in ('local_upload','parent') and original is not null and save_id is not null
                and (origin = 'parent') = (parent_revision_id is not null))
        ))
    );
