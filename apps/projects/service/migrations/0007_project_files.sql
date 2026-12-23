-- The project is the access and storage boundary. A file can be attached
-- before it is associated with a model (or never be associated with one).
alter table project_models add unique (project_id, id);
alter table project_files add column project_id uuid references projects(id);
update project_files f set project_id = m.project_id from project_models m where f.model_id = m.id;
alter table project_files
    alter column project_id set not null,
    alter column model_id drop not null,
    drop constraint project_files_model_id_fkey,
    add foreign key (project_id, model_id) references project_models(project_id, id),
    drop constraint project_files_kind_check,
    add check (kind in ('source','exchange','mesh','print','sliced','document','image','other'));
create index files_by_project on project_files(project_id);

-- A native file needs only its exact blob. 3MFs still keep their independent
-- part manifest, including old imports for which no ZIP bytes were retained.
alter table project_file_revisions
    alter column manifest drop not null,
    alter column manifest_sha256 drop not null,
    alter column source_url drop not null,
    add column parent_revision_id uuid,
    add column save_id uuid,
    add column revision_number integer not null default 1,
    add unique (file_id, id),
    add foreign key (file_id, parent_revision_id) references project_file_revisions(file_id, id),
    add check (parent_revision_id is distinct from id),
    add check ((manifest is null) = (manifest_sha256 is null)),
    add check (manifest is not null or original is not null),
    drop constraint project_file_revisions_origin_check,
    add check (
        (origin = 'manual_import' and source_url is not null and manifest is not null
            and parent_revision_id is null and save_id is null)
        or (origin in ('local_upload','parent') and original is not null and save_id is not null
            and (origin = 'parent') = (parent_revision_id is not null))
    ),
    add unique (saved_by, save_id);

-- Preserve save order for any previously retained revisions. Never infer
-- ancestry from a timestamp, file name, or the equality of two archives.
with numbered as (
    select id, row_number() over (partition by file_id order by saved_at, id) as n
    from project_file_revisions
)
update project_file_revisions r set revision_number = numbered.n
from numbered where r.id = numbered.id and numbered.n > 1;
alter table project_file_revisions add unique (file_id, revision_number);
