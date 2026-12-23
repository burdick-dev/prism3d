-- Uploads already here get a full period from the upgrade, not from the day
-- they arrived, so nothing ends without warning.
alter table project_artifacts
    add column unused_since timestamptz not null default now(),
    add column discarded_at timestamptz;

-- Whether an upload can still be used, derived each time from its protections
-- and timestamps. There is no stored 'expired' flag to fall out of date, and
-- 'removed' ends access only: it is not permission to delete bytes.
-- Periods are in hours so a session time zone cannot stretch a day.
create view project_artifact_retention as
select a.id as artifact_id,
       case when cardinality(kept.reasons) > 0 then 'kept'
            when due.at <= statement_timestamp() then 'removed'
            when a.discarded_at is not null then 'discarded'
            else 'unused' end as state,
       kept.reasons,
       case when cardinality(kept.reasons) = 0 then due.at end as removes_at
from project_artifacts a
cross join lateral (
    select array(
        select 'pinned' where a.pinned
        union
        select 'library' where exists (
            select from project_file_revisions where source_artifact_id=a.id)
        union
        select case state when 'printed' then 'recorded_print'
                          when 'uncertain' then 'unconfirmed_print'
                          else 'print' end
        from project_production_references
        where artifact_id=a.id and state <> 'released'
        order by 1
    ) as reasons
) kept
cross join lateral (
    select case when a.discarded_at is not null then a.discarded_at + interval '168 hours'
        -- A print letting go of the file is its latest use.
        else greatest(a.unused_since, (
            select max(changed_at) from project_production_references
            where artifact_id=a.id and state='released'
        )) + interval '720 hours' end as at
) due;
