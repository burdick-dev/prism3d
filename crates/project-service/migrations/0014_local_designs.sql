-- A locally authored first file has an exact original, not necessarily a
-- listing or a 3MF manifest. Keep all existing provenance rules intact.
alter table project_file_revisions
    drop constraint project_revision_provenance,
    add constraint project_revision_provenance check (
        (origin = 'external' and original is not null and saved_by is null
            and num_nonnulls(reviewed_by,captured_by) = 1 and save_id is null
            and (captured_by is null or parent_revision_id is not null))
        or (saved_by is not null and reviewed_by is null and captured_by is null and (
            (origin = 'manual_import' and source_url is not null and manifest is not null
                and parent_revision_id is null and save_id is null)
            or (origin = 'own_design' and original is not null
                and parent_revision_id is null and save_id is null)
            or (origin in ('local_upload','parent') and original is not null and save_id is not null
                and (origin = 'parent') = (parent_revision_id is not null))
        ))
    );

alter table project_snapshots alter column source_url drop not null;

-- Existing 3MF receipts and restored anchors have no local upload intent.
alter table project_imports add column intent_sha256 bytea
    check (octet_length(intent_sha256) = 32);
