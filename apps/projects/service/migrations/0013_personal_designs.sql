-- A private list has its own edit revision. No workshop or printer tables.
create table project_design_queues (
    profile_id uuid primary key,
    revision uuid not null default gen_random_uuid()
);

-- Keep retries distinguishable from new experiments even after removal,
-- without keeping a second copy of the original notes or link.
create table project_design_receipts (
    profile_id uuid not null references project_design_queues(profile_id),
    request_id uuid not null,
    id uuid not null default gen_random_uuid(),
    fingerprint bytea not null check (octet_length(fingerprint) = 32),
    primary key (profile_id, request_id),
    unique (profile_id, id)
);

create table project_designs (
    profile_id uuid not null,
    id uuid not null,
    primary key (profile_id, id),
    foreign key (profile_id, id) references project_design_receipts(profile_id, id),
    position bigint not null,
    unique (profile_id, position) deferrable initially deferred,
    status text not null default 'active' check (status in ('active', 'set_aside', 'completed')),
    details jsonb not null,
    project_id uuid,
    model_id uuid,
    revision_id uuid,
    snapshot_id uuid,
    check (num_nonnulls(model_id, revision_id, snapshot_id) <=
           case when project_id is null then 0 else 1 end)
);

-- A bookmark must not prevent deletion or confer access. Use the same
-- resolution rule for new links, list reads and returning to work.
create view project_design_list as
select d.*,
       d.project_id is null or (
           m.project_id is not null
           and (d.model_id is null or model.id is not null)
           and (d.snapshot_id is null or snapshot.id is not null)
           and (d.revision_id is null or file.id is not null)
       ) as available
from project_designs d
left join project_members m on m.profile_id = d.profile_id and m.project_id = d.project_id
left join project_models model on model.project_id = m.project_id and model.id = d.model_id
left join project_snapshots snapshot on snapshot.project_id = m.project_id and snapshot.id = d.snapshot_id
left join project_file_revisions r on r.id = d.revision_id
left join project_files file on file.project_id = m.project_id and file.id = r.file_id;
