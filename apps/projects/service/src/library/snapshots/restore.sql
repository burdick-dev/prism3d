-- $1 snapshot, $2 new project, $3 restoring profile. Generate each mapping
-- once for the entire statement; all foreign keys are checked together.
with models as materialized (
    select model_id, gen_random_uuid() as new_id, name
    from project_snapshot_models where snapshot_id=$1
), files as materialized (
    select file_id, gen_random_uuid() as new_id, model_id
    from project_snapshot_entries where snapshot_id=$1 and selected
), revisions as materialized (
    select e.revision_id, gen_random_uuid() as new_id, e.derivation_id,
           f.new_id as new_file_id,
           -- Omitted sibling branches must not leave gaps in the new history.
           row_number() over (partition by e.file_id order by r.revision_number) as number
    from project_snapshot_entries e join files f using (file_id)
    join project_file_revisions r on r.id=e.revision_id
    where e.snapshot_id=$1
), copy_models as (
    insert into project_models (id, project_id, name)
    select new_id, $2, name from models
), copy_files as (
    insert into project_files (id, project_id, file_name, kind, model_id)
    select f.new_id, $2, p.file_name, p.kind, m.new_id
    from files f join project_files p on p.id=f.file_id
    left join models m on m.model_id=f.model_id
), copy_history as (
    insert into project_file_revisions
        (id, file_id, revision_number, parent_revision_id, saved_by, saved_at,
         origin, source_url, creator, license, manifest, manifest_sha256, original,
         save_id, reviewed_by, captured_by, source_revision_id, source_artifact_id)
    select v.new_id, v.new_file_id, v.number, parent.new_id, r.saved_by, r.saved_at,
           r.origin, r.source_url, r.creator, r.license, r.manifest, r.manifest_sha256, r.original,
           case when r.save_id is not null then gen_random_uuid() end, r.reviewed_by, r.captured_by,
           r.source_revision_id, r.source_artifact_id
    from revisions v join project_file_revisions r on r.id=v.revision_id
    left join revisions parent on parent.revision_id=r.parent_revision_id
), copy_credit as (
    insert into project_revision_credits (revision_id, attribution)
    select v.new_id, c.attribution
    from revisions v join project_revision_credits c using (revision_id)
), copy_derivations as (
    insert into project_derivations
        (project_id, file_id, revision_id, tool, settings, recorded_by, recorded_at, on_save)
    select $2, v.new_file_id, v.new_id, d.tool, d.settings, d.recorded_by, d.recorded_at, d.on_save
    from revisions v join project_derivations d on d.revision_id=v.derivation_id
), copy_inputs as (
    insert into project_revision_inputs
        (project_id, revision_id, input_file_id, input_revision_id, position)
    select $2, output.new_id, input.new_file_id, input.new_id, i.position
    from revisions output join project_revision_inputs i on i.revision_id=output.derivation_id
    join revisions input on input.revision_id=i.input_revision_id
), copy_presentation as (
    insert into project_revision_presentations (revision_id, embedded, discovery)
    select v.new_id, p.embedded, p.discovery
    from revisions v join project_revision_presentations p using (revision_id)
)
insert into project_imports (profile_id, import_id, revision_id)
select $3, gen_random_uuid(), v.new_id
from revisions v join project_imports i using (revision_id);
