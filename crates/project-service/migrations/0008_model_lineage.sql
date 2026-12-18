-- Imports already have a model. Give it a stable display name without
-- inferring any association for the project's other files.
alter table project_models add column name text;
with numbered as (
    select id, row_number() over (partition by project_id order by id) as n
    from project_models
)
update project_models m set name = 'Model ' || numbered.n
from numbered where m.id = numbered.id;
alter table project_models alter column name set not null,
    add check (length(btrim(name)) between 1 and 80);
create unique index project_model_name on project_models(project_id, lower(name));

-- An imported file may now be unassigned. Its receipt, not its model,
-- determines which project appears in the Library.
create or replace view project_library as
select p.id, p.title, p.created_at, f.file_name, r.id as revision_id,
       r.source_url, r.creator, r.license, r.manifest, r.manifest_sha256,
       member.profile_id, receipt.profile_id as importing_profile_id, receipt.import_id,
       p.location_id, location.name as location_name, member.access = 'write' as can_move,
       p.location_revision
from project_imports receipt
join project_file_revisions r on r.id = receipt.revision_id
join project_files f on f.id = r.file_id
join projects p on p.id = f.project_id
join project_members member on member.project_id = p.id
join project_storage_locations location on location.id = p.location_id;

-- Save receipts compare the submitted model, not the current assignment.
alter table project_file_revisions add column save_model_id uuid references project_models(id);
alter table project_files add unique (project_id, id);

-- One operation may have many inputs. Recording an operation after upload
-- does not change the revision's origin, parent, bytes or retry receipt.
create table project_derivations (
    revision_id uuid primary key,
    project_id uuid not null,
    file_id uuid not null,
    tool text check (length(tool) between 1 and 120),
    settings text check (length(settings) between 1 and 1024),
    recorded_by uuid not null,
    recorded_at timestamptz not null default now(),
    on_save boolean not null,
    foreign key (project_id, file_id) references project_files(project_id, id),
    foreign key (file_id, revision_id) references project_file_revisions(file_id, id),
    unique (project_id, revision_id)
);

create table project_revision_inputs (
    project_id uuid not null,
    revision_id uuid not null,
    input_file_id uuid not null,
    input_revision_id uuid not null,
    position smallint not null check (position between 1 and 32),
    primary key (revision_id, input_revision_id),
    unique (revision_id, position),
    check (revision_id <> input_revision_id),
    foreign key (project_id, revision_id) references project_derivations(project_id, revision_id),
    foreign key (project_id, input_file_id) references project_files(project_id, id),
    foreign key (input_file_id, input_revision_id) references project_file_revisions(file_id, id)
);
create index revision_input_uses on project_revision_inputs(input_revision_id);

create view project_revision_lineage as
select d.revision_id, d.on_save, jsonb_build_object(
    'revision_ids', (select jsonb_agg(i.input_revision_id order by i.position)
                     from project_revision_inputs i where i.revision_id = d.revision_id),
    'tool', d.tool, 'settings', d.settings
) as derivation
from project_derivations d;
