-- Projects' PostgreSQL baseline. Profile and workflow IDs are opaque; all
-- relational references are to Projects tables in this database.

-- Discovery settings and connections are private to a profile.
create table discover_settings (
    profile_id uuid primary key,
    communities jsonb not null default '[]',
    default_provider text check (default_provider in ('searxng', 'brave', 'tavily', 'serper'))
);

create sequence discover_check_attempt;

create table discover_credentials (
    profile_id uuid not null,
    provider text not null check (provider in ('brave', 'tavily', 'serper')),
    credential bytea,
    provider_revision bigint not null default 0,
    last_check_attempt bigint,
    checked_at timestamptz,
    connection_error text,
    check (credential is not null or checked_at is null),
    check (checked_at is not null or (last_check_attempt is null and connection_error is null)),
    primary key (profile_id, provider)
);

create table discover_searxng (
    profile_id uuid primary key,
    engines text[] not null,
    revision uuid not null
);

-- Pending browser consent does not replace a current grant until verified.
create table community_accounts (
    profile_id uuid not null,
    service text not null check (service = 'myminifactory'),
    revision uuid,
    credential bytea,
    expires_at bigint,
    checked_at timestamptz,
    pending_hash bytea,
    pending_until timestamptz,
    claimed boolean not null default false,
    primary key (profile_id, service),
    check ((pending_hash is null) = (pending_until is null)),
    check ((revision is null) = (checked_at is null)),
    check ((credential is null) = (expires_at is null)),
    check (credential is null or revision is not null)
);

-- The location registry describes file destinations, independent of this
-- database. Startup registers the deployment destination if configured.
create table project_storage_locations (
    id uuid primary key default gen_random_uuid(),
    name text not null check (length(btrim(name)) between 1 and 80),
    kind text not null check (kind in ('deployment', 'external', 'filesystem')),
    created_at timestamptz not null default now(),
    endpoint text,
    bucket text,
    region text,
    credentials bytea,
    bound_destination bytea unique check (octet_length(bound_destination) = 32),
    root text unique,
    root_id uuid unique,
    revision_rules jsonb not null default '{}',
    check (
        (kind = 'external' and bucket is not null and region is not null and credentials is not null)
        or (kind in ('deployment', 'filesystem') and endpoint is null and bucket is null
            and region is null and credentials is null)
    ),
    check (
        (kind = 'filesystem' and root is not null and root_id is not null and bound_destination is null)
        or (kind <> 'filesystem' and root is null and root_id is null)
    )
);
create unique index location_name on project_storage_locations (lower(name));
create unique index deployment_location on project_storage_locations (kind) where kind = 'deployment';

create table project_storage_settings (
    singleton boolean primary key default true check (singleton),
    revision uuid not null,
    default_id uuid references project_storage_locations(id) on update cascade,
    revision_rules jsonb not null default '{}'
);
insert into project_storage_settings (revision) values (gen_random_uuid());

-- An upload lists possibly orphaned files before writing and clears the entry
-- when it commits. Removing a location does not remove or retarget its bytes.
create table project_storage_cleanup (
    id uuid primary key,
    location_id uuid not null,
    blobs jsonb not null check (jsonb_typeof(blobs) = 'array'),
    due_at timestamptz not null
);
create index project_storage_cleanup_due on project_storage_cleanup(due_at);

create table projects (
    id uuid primary key,
    title text not null check (title <> ''),
    created_at timestamptz not null default now(),
    location_id uuid not null references project_storage_locations(id),
    location_revision uuid not null default gen_random_uuid(),
    working_generation bigint not null default 0,
    support_folders jsonb not null default '{}',
    revision_rules jsonb not null default '{}'
);
create index projects_location on projects(location_id);

create table project_members (
    project_id uuid not null references projects(id),
    profile_id uuid not null,
    access text not null check (access in ('read', 'write')),
    primary key (profile_id, project_id)
);

create table project_models (
    id uuid primary key,
    project_id uuid not null references projects(id),
    name text not null check (length(btrim(name)) between 1 and 80),
    unique (project_id, id)
);
create unique index project_model_name on project_models(project_id, lower(name));

-- The project is the access and storage boundary. Model assignment is optional
-- and cannot refer to another project's model.
create table project_files (
    id uuid primary key,
    model_id uuid,
    kind text not null check (kind in ('source','exchange','mesh','print','sliced','document','image','other')),
    file_name text not null,
    project_id uuid not null references projects(id),
    working_path text,
    foreign key (project_id, model_id) references project_models(project_id, id),
    unique (project_id, id)
);
create index files_by_project on project_files(project_id);

-- A private upload is neither a Library file nor a request to print. If
-- cleanup takes over its bytes, the row still guards retries and print holds.
create table project_artifacts (
    id uuid primary key default gen_random_uuid(),
    profile_id uuid not null,
    upload_id uuid not null,
    created_at timestamptz not null default now(),
    location_id uuid references project_storage_locations(id),
    origin text not null default 'device' check (origin = 'device'),
    scope text not null default 'private' check (scope = 'private'),
    kind text not null check (kind in ('gcode', 'bgcode', 'sliced_3mf')),
    original jsonb not null check ((
        jsonb_typeof(original->'file_name') = 'string'
        and length(original->>'file_name') > 0
        and jsonb_typeof(original->'size') = 'number'
        and (original->>'size')::bigint > 0
        and original->>'sha256' ~ '^[0-9a-f]{64}$'
    ) is true),
    plates jsonb not null check (jsonb_array_length(plates) > 0),
    manifest jsonb,
    manifest_sha256 bytea check (octet_length(manifest_sha256) = 32),
    pinned boolean not null default false,
    unused_since timestamptz not null default now(),
    discarded_at timestamptz,
    unique (profile_id, upload_id),
    unique (profile_id, id),
    check ((kind = 'sliced_3mf') = (manifest is not null)),
    check ((manifest is null) = (manifest_sha256 is null))
);
create index project_artifacts_location on project_artifacts(location_id);

-- One rule for settings, location removal, and startup rebinding.
create view project_location_references as
    select location_id from projects
    union all
    select location_id from project_artifacts;

-- A package manifest describes parts, not the bytes of the enclosing file.
-- An edit parent is in the same file; a new history may cite a source revision
-- or a deliberately copied private artifact.
create table project_file_revisions (
    id uuid primary key,
    file_id uuid not null references project_files(id),
    saved_by uuid,
    saved_at timestamptz not null default now(),
    origin text not null,
    source_url text,
    creator text,
    license text,
    manifest jsonb,
    manifest_sha256 bytea check (octet_length(manifest_sha256) = 32),
    original jsonb,
    parent_revision_id uuid,
    save_id uuid,
    revision_number integer not null default 1,
    save_model_id uuid references project_models(id),
    reviewed_by uuid,
    captured_by uuid,
    pinned boolean not null default false,
    source_revision_id uuid references project_file_revisions(id),
    source_artifact_id uuid,
    unique (file_id, id),
    unique (file_id, revision_number),
    unique (saved_by, save_id),
    foreign key (file_id, parent_revision_id) references project_file_revisions(file_id, id),
    foreign key (saved_by, source_artifact_id) references project_artifacts(profile_id, id),
    check (parent_revision_id is distinct from id),
    check ((manifest is null) = (manifest_sha256 is null)),
    check (manifest is not null or original is not null),
    check (source_revision_id is distinct from id),
    check ((origin = 'revision') = (source_revision_id is not null)),
    check (source_artifact_id is null or
        (origin = 'local_upload' and saved_by is not null and parent_revision_id is null)),
    constraint project_revision_provenance check (
        (origin = 'external' and original is not null and saved_by is null
            and num_nonnulls(reviewed_by, captured_by) = 1 and save_id is null
            and (captured_by is null or parent_revision_id is not null))
        or (saved_by is not null and reviewed_by is null and captured_by is null and (
            (origin = 'manual_import' and source_url is not null and manifest is not null
                and parent_revision_id is null and save_id is null)
            or (origin in ('own_design', 'attributed_import', 'revision') and original is not null
                and parent_revision_id is null and save_id is null)
            or (origin in ('local_upload', 'parent') and original is not null and save_id is not null
                and (origin = 'parent') = (parent_revision_id is not null))
        ))
    ),
    constraint valid_original check (
        original is null or (
            jsonb_typeof(original) = 'object'
            and jsonb_typeof(original->'file_name') = 'string'
            and length(original->>'file_name') > 0
            and jsonb_typeof(original->'size') = 'number'
            and (original->>'size')::bigint > 0
            and original->>'sha256' ~ '^[0-9a-f]{64}$'
        ) is true
    )
);
create index project_revision_sources on project_file_revisions(source_revision_id)
    where source_revision_id is not null;
create index project_revision_children on project_file_revisions(parent_revision_id)
    where parent_revision_id is not null;
create index project_artifact_sources on project_file_revisions(source_artifact_id)
    where source_artifact_id is not null;

-- Receipts refer to exact revisions. Grouped receipts also cover later uploads
-- to an existing project without changing its Library cover.
create table project_imports (
    profile_id uuid not null,
    import_id uuid not null,
    revision_id uuid not null unique references project_file_revisions(id),
    intent_sha256 bytea check (octet_length(intent_sha256) = 32),
    primary key (profile_id, import_id)
);

create table project_grouped_imports (
    profile_id uuid not null,
    import_id uuid not null,
    project_id uuid not null references projects(id),
    intent_sha256 bytea not null check (octet_length(intent_sha256) = 32),
    entries jsonb not null check (jsonb_array_length(entries) between 1 and 32),
    primary key (profile_id, import_id)
);

create view project_library as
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

create table project_revision_presentations (
    revision_id uuid primary key references project_file_revisions(id),
    embedded jsonb not null,
    discovery jsonb
);

-- Recording an operation after upload cannot change the saved revision.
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

create view project_revision_edges as
    select id as child, parent_revision_id as source
    from project_file_revisions where parent_revision_id is not null
    union all
    select revision_id, input_revision_id from project_revision_inputs;

-- A restore copies the credit, not an independent grant. Keep evidence out
-- of projections used by the Library, working directory and ZIP.
create table project_usage_reviews (
    id uuid primary key default gen_random_uuid(),
    profile_id uuid not null,
    location_id uuid not null,
    basis text not null check (basis in ('own_design', 'permission')),
    uses jsonb not null check (uses @> '{"managed_storage":"allowed","editable_copy":"allowed"}'),
    evidence jsonb,
    check (basis = 'own_design' or evidence is not null)
);

create table project_revision_credits (
    revision_id uuid primary key references project_file_revisions(id),
    attribution jsonb not null,
    review_id uuid references project_usage_reviews(id)
);

create view project_revision_attribution as
select c.revision_id, c.attribution,
       case when u.id is not null then jsonb_build_object(
           'basis', u.basis, 'uses', u.uses,
           'in_scope', p.location_id=u.location_id and exists (
               select from project_members m where m.project_id=p.id and m.profile_id=u.profile_id
           ) and not exists (
               select from project_members m where m.project_id=p.id and m.profile_id<>u.profile_id
           )) end as permissions
from project_revision_credits c
join project_file_revisions r on r.id=c.revision_id
join project_files f on f.id=r.file_id
join projects p on p.id=f.project_id
left join project_usage_reviews u on u.id=c.review_id;

-- The exact server-generated manifest is the baseline for future edits.
-- A new location binding needs its own publication even after moving back.
create table project_working_directories (
    project_id uuid primary key references projects(id),
    location_revision uuid not null,
    generation bigint not null check (generation > 0),
    manifest bytea not null check (octet_length(manifest) between 1 and 4194304)
);

-- A name absent from project.json may still be in use by an external editor.
-- Keep this ledger across moves and even when a location is unregistered.
create table project_working_paths (
    project_id uuid not null references projects(id),
    path text not null,
    revision_id uuid not null references project_file_revisions(id),
    copied_to uuid,
    size bigint,
    sha256 text,
    location_id uuid not null,
    check (num_nonnulls(copied_to, size, sha256) in (0, 3)),
    primary key (project_id, location_id, path)
);

-- Freeze mutable organization and attribution, not storage bindings or blobs.
create table project_snapshots (
    id uuid primary key default gen_random_uuid(),
    project_id uuid not null references projects(id),
    generation bigint not null check (generation > 0),
    created_by uuid not null,
    created_at timestamptz not null default clock_timestamp(),
    request_id uuid not null,
    name text not null check (length(name) between 1 and 100),
    description text check (length(description) between 1 and 2000),
    created_as_release boolean not null,
    released_by uuid,
    title text not null,
    source_url text,
    creator text,
    license text,
    unique (project_id, id),
    unique (project_id, created_by, request_id)
);
create unique index project_snapshot_name on project_snapshots(project_id, lower(name));

create table project_snapshot_models (
    snapshot_id uuid not null,
    project_id uuid not null,
    model_id uuid not null,
    name text not null,
    primary key (snapshot_id, model_id),
    foreign key (project_id, snapshot_id) references project_snapshots(project_id, id),
    foreign key (project_id, model_id) references project_models(project_id, id)
);

-- A snapshot never follows a derivation recorded after its capture.
create table project_snapshot_entries (
    snapshot_id uuid not null,
    project_id uuid not null,
    file_id uuid not null,
    model_id uuid,
    revision_id uuid not null,
    selected boolean not null,
    derivation_id uuid check (derivation_id = revision_id),
    primary key (snapshot_id, revision_id),
    foreign key (project_id, snapshot_id) references project_snapshots(project_id, id),
    foreign key (snapshot_id, model_id) references project_snapshot_models(snapshot_id, model_id),
    foreign key (project_id, file_id) references project_files(project_id, id),
    foreign key (file_id, revision_id) references project_file_revisions(file_id, id),
    foreign key (project_id, derivation_id) references project_derivations(project_id, revision_id)
);
create unique index snapshot_selection on project_snapshot_entries(snapshot_id, file_id) where selected;
create index snapshot_protection on project_snapshot_entries(project_id, revision_id);

create view project_snapshot_summaries as
select s.id, s.project_id, s.name, s.description, s.created_by,
       to_char(s.created_at at time zone 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') as created_at,
       s.generation, s.released_by is not null as release,
       (select count(*) from project_snapshot_entries e where e.snapshot_id=s.id and selected) as file_count
from project_snapshots s;

create table project_snapshot_restores (
    source_project_id uuid not null,
    snapshot_id uuid not null,
    location_revision uuid not null,
    restored_by uuid not null,
    request_id uuid not null,
    title text not null,
    project_id uuid not null unique references projects(id),
    primary key (source_project_id, restored_by, request_id),
    foreign key (source_project_id, snapshot_id) references project_snapshots(project_id, id)
);

create table project_design_queues (
    profile_id uuid primary key,
    revision uuid not null default gen_random_uuid()
);

-- Keep retries distinct from new requests even after removal, without keeping
-- a second copy of the original notes or link.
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
    position bigint not null,
    status text not null default 'active' check (status in ('active', 'set_aside', 'completed')),
    details jsonb not null,
    project_id uuid,
    model_id uuid,
    revision_id uuid,
    snapshot_id uuid,
    primary key (profile_id, id),
    foreign key (profile_id, id) references project_design_receipts(profile_id, id),
    unique (profile_id, position) deferrable initially deferred,
    check (num_nonnulls(model_id, revision_id, snapshot_id) <=
           case when project_id is null then 0 else 1 end)
);

-- A bookmark does not confer access or prevent deletion.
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

-- A hold protects stored bytes, not an authorization to start a machine.
create type project_hold_state as enum ('pending', 'live', 'uncertain', 'released', 'printed');
create table project_production_references (
    id uuid primary key,
    profile_id uuid not null,
    project_id uuid references projects(id),
    revision_id uuid references project_file_revisions(id),
    artifact_id uuid,
    state project_hold_state not null default 'pending',
    created_at timestamptz not null default clock_timestamp(),
    changed_at timestamptz not null default clock_timestamp(),
    -- NULL is a whole-input hold, not a plate inferred from package order.
    plate_number bigint check (plate_number between 1 and 4294967295),
    input_id uuid,
    input_request uuid,
    input_store uuid,
    input_generation uuid,
    input_digest bytea,
    input_size bigint,
    foreign key (profile_id, artifact_id) references project_artifacts(profile_id, id),
    check (num_nonnulls(revision_id, artifact_id) = 1),
    check ((project_id is null) = (revision_id is null)),
    constraint protected_loose_input check ((
        case when input_id is null then
            num_nonnulls(input_request, input_store, input_generation, input_digest, input_size) = 0
        else
            artifact_id is not null and plate_number is null
            and input_store is not null and input_generation is not null
            and octet_length(input_digest) = 32 and input_size between 1 and 67108864
            and (input_request is not null or state in ('pending', 'released'))
        end
    ) is true)
);
create index project_held_revisions on project_production_references(project_id, revision_id)
    where state <> 'released' and revision_id is not null;
create index project_held_artifacts on project_production_references(artifact_id)
    where state <> 'released' and artifact_id is not null;
-- Request and execution IDs have separate namespaces. An execution ID cannot
-- be reused under a new request, even when both select identical bytes.
create unique index project_loose_input_ids
    on project_production_references (input_id, (input_request is not null));

-- Derive retention from protections and timestamps instead of storing an expiry
-- flag. Once cleanup has the bytes, even a later print cannot revive the upload.
create view project_artifact_retention as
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
    -- A release is use. Use hours so a session time zone cannot stretch a day.
    select case when a.discarded_at is not null then a.discarded_at + interval '168 hours'
        else greatest(a.unused_since, (
            select max(changed_at) from project_production_references
            where artifact_id=a.id and state='released'
        )) + interval '720 hours' end as at
) due;
