-- Like the working manifest, select by save order, not by branch or clock.
-- Follow both kinds of edges, visiting shared inputs just once. Keep the
-- Library import receipt even for a legacy project with disconnected roots.
with recursive selected as (
    select latest.id
    from project_files f join lateral (
        select id from project_file_revisions where file_id=f.id
        order by revision_number desc limit 1
    ) latest on true
    where f.project_id=$1
), edges(child, source) as not materialized (
    select id, parent_revision_id from project_file_revisions where parent_revision_id is not null
    union all
    select revision_id, input_revision_id from project_revision_inputs where project_id=$1
), required(id) as (
    (select id from selected
     union
     select i.revision_id from project_imports i
     join project_file_revisions r on r.id=i.revision_id
     join project_files f on f.id=r.file_id where f.project_id=$1)
    union
    select edges.source from required join edges on edges.child=required.id
)
insert into project_snapshot_entries
    (snapshot_id, project_id, file_id, model_id, revision_id, selected, derivation_id)
select $2, f.project_id, f.id, f.model_id, r.id, s.id is not null, d.revision_id
from required join project_file_revisions r on r.id=required.id
join project_files f on f.id=r.file_id
left join selected s on s.id=r.id
left join project_derivations d on d.revision_id=r.id;
