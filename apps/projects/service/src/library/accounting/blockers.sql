-- A surviving dependency chain must cross the selection boundary at least
-- once. Internal links are not blockers when both ends go away together.
with chosen as (select unnest($1::uuid[]) as id)
select 'dependency' where exists (
    select from project_revision_edges e join chosen c on c.id=e.source
    where e.child not in (select id from chosen)
) or exists (
    select from project_file_revisions r join chosen c on c.id=r.source_revision_id
    where r.id not in (select id from chosen)
)
union
select 'snapshot' where exists (
    select from project_snapshot_entries e join chosen c on c.id=e.revision_id
)
union
select 'pinned' where exists (
    select from project_file_revisions r join chosen c on c.id=r.id where r.pinned
) or exists (select from project_artifacts where id=$2 and pinned)
union
select 'attachment' where exists (
    select from project_file_revisions where source_artifact_id=$2
)
union
select case when state='printed' then 'recorded_print' else 'production' end
from project_production_references
where state<>'released' and (revision_id in (select id from chosen) or artifact_id=$2)
