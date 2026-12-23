-- A usage report walks the whole ancestry. A removal stops *before*
-- a surviving sibling's parent, and never consumes the original.
with recursive tail(id, parent) as (
    select r.id, r.parent_revision_id
    from project_file_revisions r join project_files f on f.id=r.file_id
    where f.project_id=$1 and r.id=$2 and r.parent_revision_id is not null
      and not exists (select from project_file_revisions where parent_revision_id=r.id)
    union
    select r.id, r.parent_revision_id
    from tail t join project_file_revisions r on r.id=t.parent
    where r.parent_revision_id is not null and not exists (
        select from project_file_revisions sibling
        where sibling.parent_revision_id=r.id and sibling.id<>t.id
    )
)
select id from tail
union all
select r.id from project_files f join project_file_revisions r on r.file_id=f.id
where $2 is null and f.project_id=$1
