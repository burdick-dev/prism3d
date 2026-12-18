-- A reviewer can attest to the bytes they accepted, not who edited them.
-- check3 is migration 7's table-level origin constraint.
alter table project_file_revisions
    drop constraint project_file_revisions_check3,
    alter column saved_by drop not null,
    add column reviewed_by uuid,
    add constraint project_revision_provenance check (
        (origin = 'external' and original is not null and saved_by is null
            and reviewed_by is not null and save_id is null)
        or (saved_by is not null and reviewed_by is null and (
            (origin = 'manual_import' and source_url is not null and manifest is not null
                and parent_revision_id is null and save_id is null)
            or (origin in ('local_upload','parent') and original is not null and save_id is not null
                and (origin = 'parent') = (parent_revision_id is not null))
        ))
    );

-- In-place edits can leave different revisions at the same relative path
-- on two drives. A location ID survives a round trip, unlike a binding
-- revision. Keep the ledger when unregistering an unused location.
alter table project_working_paths add column location_id uuid;
update project_working_paths w set location_id=p.location_id
from projects p where p.id=w.project_id;
alter table project_working_paths
    alter column location_id set not null,
    drop constraint project_working_paths_pkey,
    add primary key (project_id, location_id, path);

-- A confirmed external path is a preference, not a promise that the same
-- name will be available at the destination of a future move.
alter table project_files
    add column working_path text;
