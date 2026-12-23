-- Stored bytes that may no longer be needed, and when to check. An upload
-- lists its own before writing and clears the entry when it commits, so an
-- interrupted one leaves a record of what to remove. An entry is a request
-- to check, not proof: shared bytes stay while anything still uses them.
create table project_storage_cleanup (
    id uuid primary key,
    -- Not a foreign key. Removing a location leaves its files alone.
    location_id uuid not null,
    blobs jsonb not null check (jsonb_typeof(blobs) = 'array'),
    due_at timestamptz not null
);
create index project_storage_cleanup_due on project_storage_cleanup(due_at);

-- An upload without a location has been handed to cleanup. Its row stays so
-- a delayed retry is refused and print holds keep their target.
alter table project_artifacts alter column location_id drop not null;

-- As in migration 28, except that nothing brings back an upload whose bytes
-- have been handed over, not even a print recorded afterwards.
create or replace view project_artifact_retention as
select a.id as artifact_id,
       case when a.location_id is null then 'removed'
            when cardinality(kept.reasons) > 0 then 'kept'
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
