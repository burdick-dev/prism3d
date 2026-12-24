-- The graph is project-local. Walk edit parents and recorded inputs once,
-- including when several independent holds depend on the same revision.
with recursive roots(id) as (
    select input_revision_id from project_revision_inputs where project_id=$1
    union all
    select r.id from project_files f join project_file_revisions r on r.file_id=f.id
    where f.project_id=$1 and (r.pinned or exists (
        select 1 from project_file_revisions copy where copy.source_revision_id=r.id))
    union all
    select revision_id from project_production_references
    where project_id=$1 and revision_id is not null and state <> 'released'
), required(id) as (
    select id from roots
    union
    select e.source from required r join project_revision_edges e on e.child=r.id
)
select id from required
union
-- Snapshots already froze their own dependency closure at capture.
select revision_id from project_snapshot_entries where project_id=$1
