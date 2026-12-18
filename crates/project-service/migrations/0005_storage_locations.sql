create table project_storage_locations (
    id uuid primary key default gen_random_uuid(),
    name text not null check (length(btrim(name)) between 1 and 80),
    kind text not null check (kind in ('deployment','external','filesystem','legacy')),
    created_at timestamptz not null default now(),
    endpoint text,
    bucket text,
    region text,
    credentials bytea,
    bound_destination bytea unique check (octet_length(bound_destination) = 32),
    root text unique,
    root_id uuid unique,
    check (
        (kind in ('external','legacy') and bucket is not null and region is not null and credentials is not null)
        or (kind in ('deployment','filesystem') and endpoint is null and bucket is null and region is null and credentials is null)
    ),
    check (
        (kind = 'filesystem' and root is not null and root_id is not null and bound_destination is null)
        or (kind <> 'filesystem' and root is null and root_id is null)
    )
);
create unique index location_name on project_storage_locations (lower(name));
create unique index deployment_location on project_storage_locations (kind) where kind = 'deployment';

-- Keep the original destination digest (including its mode) and ciphertext.
-- Only the service knows the deployment configuration; it reconciles this
-- row under the singleton lock before accepting requests.
insert into project_storage_locations (name,kind,endpoint,bucket,region,credentials,bound_destination)
select 'Workshop Library', case when bucket is null then 'deployment' else 'legacy' end,
       endpoint,bucket,region,credentials,bound_destination
from project_storage_settings
where bucket is not null or bound_destination is not null or exists(select 1 from projects);

alter table project_storage_settings
    add column default_id uuid references project_storage_locations(id) on update cascade,
    drop column endpoint, drop column bucket, drop column region,
    drop column credentials, drop column bound_destination;
update project_storage_settings set default_id = (select id from project_storage_locations)
where singleton and default_id is null;

alter table projects
    add column location_id uuid references project_storage_locations(id),
    add column location_revision uuid not null default gen_random_uuid();
update projects set location_id = (select default_id from project_storage_settings where singleton)
where location_id is null;
alter table projects alter column location_id set not null;
create index projects_location on projects(location_id);

create or replace view project_library as
select p.id, p.title, p.created_at, f.file_name, r.id as revision_id,
       r.source_url, r.creator, r.license, r.manifest, r.manifest_sha256,
       member.profile_id, receipt.profile_id as importing_profile_id, receipt.import_id,
       p.location_id, location.name as location_name, member.access = 'write' as can_move,
       p.location_revision
from project_imports receipt
join project_file_revisions r on r.id = receipt.revision_id
join project_files f on f.id = r.file_id
join project_models m on m.id = f.model_id
join projects p on p.id = m.project_id
join project_members member on member.project_id = p.id
join project_storage_locations location on location.id = p.location_id;
