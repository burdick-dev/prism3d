-- The SQLite transaction owns these frozen mappings until the fork commits.
-- Insert all edit parents and children together; then copy only the
-- derivations and presentations selected by this snapshot.
insert into project_models (id, project_id, name)
select new_id, project, name from temp.restore_models cross join temp.restore_context;

insert into project_files (id, project_id, file_name, kind, model_id)
select f.new_id, context.project, p.file_name, p.kind, m.new_id
from temp.restore_files f
join project_files p on p.id=f.file_id
left join temp.restore_models m on m.model_id=f.model_id
cross join temp.restore_context context;

insert into project_file_revisions
    (id, file_id, revision_number, parent_revision_id, saved_by, saved_at,
     origin, source_url, creator, license, manifest, manifest_sha256, original,
     save_id, reviewed_by, captured_by, source_revision_id, source_artifact_id)
select v.new_id, v.new_file_id, v.number, parent.new_id, r.saved_by, r.saved_at,
       r.origin, r.source_url, r.creator, r.license, r.manifest, r.manifest_sha256, r.original,
       v.save_id, r.reviewed_by, r.captured_by, r.source_revision_id, r.source_artifact_id
from temp.restore_revisions v
join project_file_revisions r on r.id=v.revision_id
left join temp.restore_revisions parent on parent.revision_id=r.parent_revision_id;

insert into project_revision_credits (revision_id, attribution)
select v.new_id, c.attribution
from temp.restore_revisions v join project_revision_credits c using (revision_id);

insert into project_derivations
    (project_id, file_id, revision_id, tool, settings, recorded_by, recorded_at, on_save)
select context.project, v.new_file_id, v.new_id, d.tool, d.settings, d.recorded_by, d.recorded_at, d.on_save
from temp.restore_revisions v
join project_derivations d on d.revision_id=v.derivation_id
cross join temp.restore_context context;

insert into project_revision_inputs
    (project_id, revision_id, input_file_id, input_revision_id, position)
select context.project, output.new_id, input.new_file_id, input.new_id, i.position
from temp.restore_revisions output
join project_revision_inputs i on i.revision_id=output.derivation_id
join temp.restore_revisions input on input.revision_id=i.input_revision_id
cross join temp.restore_context context;

insert into project_revision_presentations (revision_id, embedded, discovery)
select v.new_id, p.embedded, p.discovery
from temp.restore_revisions v join project_revision_presentations p using (revision_id);
