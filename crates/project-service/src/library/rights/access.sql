-- Start from exact revisions, never file heads. A later lineage annotation
-- may add a restriction to an already captured snapshot. Do not extend
-- that snapshot silently: require a fresh capture for a new source OR a
-- new edge between two already captured revisions. Restore only copies
-- the frozen edges, and must not lose restrictions along the new edge.
with recursive edges(child, source) as not materialized (
    select id, parent_revision_id from project_file_revisions where parent_revision_id is not null
    union all
    select revision_id, input_revision_id from project_revision_inputs
), required(root, id) as (
    -- Scan candidates are independent edits. A snapshot or a single edit
    -- with multiple inputs needs one decision over the whole set (null root).
    (select case when $5 then id end, id from unnest($1::uuid[]) as parents(id)
     union select null, revision_id from project_snapshot_entries where snapshot_id=$2 and project_id=$3)
    union
    select required.root, edges.source from required join edges on child=required.id
), decisions as (
    select required.root, u.id as review,
           u.profile_id=$4 and u.location_id=p.location_id
               and not exists(select from project_members m where m.project_id=p.id and m.profile_id<>$4)
               and ($2 is null or (e.revision_id is not null
                   and e.derivation_id is not distinct from d.revision_id)) as in_scope,
           u.uses
    from required
    join project_file_revisions r on r.id=required.id
    join project_files f on f.id=r.file_id
    join projects p on p.id=f.project_id
    left join project_revision_credits c on c.revision_id=r.id
    left join project_usage_reviews u on u.id=c.review_id
    left join project_snapshot_entries e on e.snapshot_id=$2 and e.revision_id=r.id
    left join project_derivations d on d.revision_id=r.id
    where p.id=$3
)
select root, action,
       case when count(review)=0 then 'unreviewed'
            when bool_or(uses->>action='restricted') then 'restricted'
            when bool_and(coalesce(in_scope and uses->>action='allowed',false)) then 'allowed'
            else 'unknown' end as decision
from decisions cross join unnest(array['zip_export','restore','remix']) action
where not $5 or action='remix'
group by root, action
