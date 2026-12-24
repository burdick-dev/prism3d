-- Projects' private SQLite baseline. Enable foreign_keys and register the
-- projects_fold name collation on every connection.
-- UUIDs are SQLx BLOBs. UTC timestamps use six fractional digits so ordinary
-- comparisons and indexes use time order. Profile and workflow IDs are opaque.
create temp table projects_empty_database (
    empty integer not null constraint projects_requires_empty_database check (empty = 1)
) strict;
insert into projects_empty_database
select not exists (
    select 1 from main.sqlite_schema
    where name not like 'sqlite\_%' escape '\' and name <> '_sqlx_migrations'
);
drop table projects_empty_database;

-- Discovery settings and connections are private to a profile.
create table discover_settings (
    profile_id blob not null primary key check (length(profile_id) = 16),
    communities text not null default '[]' check (json_valid(communities)),
    default_provider text check (default_provider in ('searxng', 'brave', 'tavily', 'serper'))
) strict;

-- Allocate the next value while reading the credential in a write transaction.
create table discover_check_attempt (
    singleton integer not null primary key default 1 check (singleton = 1),
    value integer not null default 0
) strict, without rowid;
insert into discover_check_attempt default values;

create table discover_credentials (
    profile_id blob not null check (length(profile_id) = 16),
    provider text not null check (provider in ('brave', 'tavily', 'serper')),
    credential blob,
    provider_revision integer not null default 0,
    last_check_attempt integer,
    checked_at text,
    connection_error text,
    check (credential is not null or checked_at is null),
    check (checked_at is not null or (last_check_attempt is null and connection_error is null)),
    primary key (profile_id, provider)
) strict;

create table discover_searxng (
    profile_id blob not null primary key check (length(profile_id) = 16),
    engines text not null check (json_valid(engines) and json_type(engines) = 'array'),
    revision blob not null check (length(revision) = 16)
) strict;

-- Pending browser consent does not replace a current grant until verified.
create table community_accounts (
    profile_id blob not null check (length(profile_id) = 16),
    service text not null check (service = 'myminifactory'),
    revision blob check (length(revision) = 16),
    credential blob,
    expires_at integer,
    checked_at text,
    pending_hash blob,
    pending_until text,
    claimed integer not null default 0 check (claimed in (0, 1)),
    primary key (profile_id, service),
    check ((pending_hash is null) = (pending_until is null)),
    check ((revision is null) = (checked_at is null)),
    check ((credential is null) = (expires_at is null)),
    check (credential is null or revision is not null)
) strict;

-- The location registry describes file destinations, independent of this
-- database. Startup registers the deployment destination if configured.
create table project_storage_locations (
    id blob not null primary key default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(id) = 16),
    name text not null check (length(trim(name)) between 1 and 80),
    kind text not null constraint project_location_kind check (kind in ('deployment', 'external', 'filesystem', 'managed')),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    endpoint text,
    bucket text,
    region text,
    credentials blob,
    bound_destination blob unique check (length(bound_destination) = 32),
    root text unique,
    root_id blob unique check (length(root_id) = 16),
    revision_rules text not null default '{}' check (json_valid(revision_rules)),
    constraint project_location_fields check (
        (kind = 'external' and bucket is not null and region is not null and credentials is not null)
        or (kind in ('deployment', 'filesystem', 'managed') and endpoint is null and bucket is null
            and region is null and credentials is null)
    ),
    check (
        (kind = 'filesystem' and root is not null and root_id is not null and bound_destination is null)
        or (kind <> 'filesystem' and root is null and root_id is null)
    )
) strict;
create unique index location_name on project_storage_locations (name collate projects_fold);
create unique index deployment_location on project_storage_locations (kind) where kind = 'deployment';

-- 0002 admits managed locations. A removable guard keeps 0001's accepted
-- kinds identical to PostgreSQL without rebuilding a referenced table in 0002.
create trigger project_no_managed_location_insert
before insert on project_storage_locations when new.kind = 'managed'
begin
    select raise(abort, 'managed locations require Projects migration 0002');
end;
create trigger project_no_managed_location_update
before update of kind on project_storage_locations when new.kind = 'managed'
begin
    select raise(abort, 'managed locations require Projects migration 0002');
end;

create table project_storage_settings (
    singleton integer not null primary key default 1 check (singleton = 1),
    revision blob not null check (length(revision) = 16),
    default_id blob references project_storage_locations(id) on update cascade check (length(default_id) = 16),
    revision_rules text not null default '{}' check (json_valid(revision_rules))
) strict, without rowid;
insert into project_storage_settings (revision) values (
    unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
        || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
);

-- An upload lists possibly orphaned files before writing and clears the entry
-- when it commits. Removing a location does not remove or retarget its bytes.
create table project_storage_cleanup (
    id blob not null primary key check (length(id) = 16),
    location_id blob not null check (length(location_id) = 16),
    blobs text not null check (json_valid(blobs) and json_type(blobs) = 'array'),
    due_at text not null
) strict;
create index project_storage_cleanup_due on project_storage_cleanup(due_at);

create table projects (
    id blob not null primary key check (length(id) = 16),
    title text not null check (title <> ''),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    location_id blob not null references project_storage_locations(id) check (length(location_id) = 16),
    location_revision blob not null default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(location_revision) = 16),
    working_generation integer not null default 0,
    support_folders text not null default '{}' check (json_valid(support_folders)),
    revision_rules text not null default '{}' check (json_valid(revision_rules))
) strict;
create index projects_location on projects(location_id);

create table project_members (
    project_id blob not null references projects(id) check (length(project_id) = 16),
    profile_id blob not null check (length(profile_id) = 16),
    access text not null check (access in ('read', 'write')),
    primary key (profile_id, project_id)
) strict;

create table project_models (
    id blob not null primary key check (length(id) = 16),
    project_id blob not null references projects(id) check (length(project_id) = 16),
    name text not null check (length(trim(name)) between 1 and 80),
    unique (project_id, id)
) strict;
create unique index project_model_name on project_models(project_id, name collate projects_fold);

-- The project is the access and storage boundary. Model assignment is optional
-- and cannot refer to another project's model.
create table project_files (
    id blob not null primary key check (length(id) = 16),
    model_id blob check (length(model_id) = 16),
    kind text not null check (kind in ('source','exchange','mesh','print','sliced','document','image','other')),
    file_name text not null,
    project_id blob not null references projects(id) check (length(project_id) = 16),
    working_path text,
    foreign key (project_id, model_id) references project_models(project_id, id),
    unique (project_id, id)
) strict;
create index files_by_project on project_files(project_id);

-- A private upload is neither a Library file nor a request to print. If
-- cleanup takes over its bytes, the row still guards retries and print holds.
create table project_artifacts (
    id blob not null primary key default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(id) = 16),
    profile_id blob not null check (length(profile_id) = 16),
    upload_id blob not null check (length(upload_id) = 16),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    location_id blob references project_storage_locations(id) check (length(location_id) = 16),
    origin text not null default 'device' check (origin = 'device'),
    scope text not null default 'private' check (scope = 'private'),
    kind text not null check (kind in ('gcode', 'bgcode', 'sliced_3mf')),
    original text not null check ((
        json_valid(original)
        and json_type(original, '$.file_name') = 'text'
        and length(json_extract(original, '$.file_name')) > 0
        and json_type(original, '$.size') = 'integer'
        and typeof(json_extract(original, '$.size')) = 'integer'
        and json_extract(original, '$.size') > 0
        and json_type(original, '$.sha256') = 'text'
        and length(json_extract(original, '$.sha256')) = 64
        and json_extract(original, '$.sha256') not glob '*[^0-9a-f]*'
        and instr(json_extract(original, '$.sha256'), char(0)) = 0
    ) is true),
    plates text not null check (json_valid(plates) and json_type(plates) = 'array' and json_array_length(plates) > 0),
    manifest text check (json_valid(manifest) or manifest is null),
    manifest_sha256 blob check (length(manifest_sha256) = 32),
    pinned integer not null default 0 check (pinned in (0, 1)),
    unused_since text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    discarded_at text,
    unique (profile_id, upload_id),
    unique (profile_id, id),
    check ((kind = 'sliced_3mf') = (manifest is not null)),
    check ((manifest is null) = (manifest_sha256 is null))
) strict;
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
    id blob not null primary key check (length(id) = 16),
    file_id blob not null references project_files(id) check (length(file_id) = 16),
    saved_by blob check (length(saved_by) = 16),
    saved_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    origin text not null,
    source_url text,
    creator text,
    license text,
    manifest text check (json_valid(manifest) or manifest is null),
    manifest_sha256 blob check (length(manifest_sha256) = 32),
    original text,
    parent_revision_id blob check (length(parent_revision_id) = 16),
    save_id blob check (length(save_id) = 16),
    revision_number integer not null default 1 check (revision_number between -2147483648 and 2147483647),
    save_model_id blob references project_models(id) check (length(save_model_id) = 16),
    reviewed_by blob check (length(reviewed_by) = 16),
    captured_by blob check (length(captured_by) = 16),
    pinned integer not null default 0 check (pinned in (0, 1)),
    source_revision_id blob references project_file_revisions(id) check (length(source_revision_id) = 16),
    source_artifact_id blob check (length(source_artifact_id) = 16),
    unique (file_id, id),
    unique (file_id, revision_number),
    unique (saved_by, save_id),
    foreign key (file_id, parent_revision_id) references project_file_revisions(file_id, id),
    foreign key (saved_by, source_artifact_id) references project_artifacts(profile_id, id),
    check (parent_revision_id is not id),
    check ((manifest is null) = (manifest_sha256 is null)),
    check (manifest is not null or original is not null),
    check (source_revision_id is not id),
    check ((origin = 'revision') = (source_revision_id is not null)),
    check (source_artifact_id is null or
        (origin = 'local_upload' and saved_by is not null and parent_revision_id is null)),
    constraint project_revision_provenance check (
        (origin = 'external' and original is not null and saved_by is null
            and (reviewed_by is null) <> (captured_by is null) and save_id is null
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
            json_valid(original)
            and json_type(original, '$.file_name') = 'text'
            and length(json_extract(original, '$.file_name')) > 0
            and json_type(original, '$.size') = 'integer'
            and typeof(json_extract(original, '$.size')) = 'integer'
            and json_extract(original, '$.size') > 0
            and json_type(original, '$.sha256') = 'text'
            and length(json_extract(original, '$.sha256')) = 64
            and json_extract(original, '$.sha256') not glob '*[^0-9a-f]*'
            and instr(json_extract(original, '$.sha256'), char(0)) = 0
        ) is true
    )
) strict;
create index project_revision_sources on project_file_revisions(source_revision_id)
    where source_revision_id is not null;
create index project_revision_children on project_file_revisions(parent_revision_id)
    where parent_revision_id is not null;
create index project_artifact_sources on project_file_revisions(source_artifact_id)
    where source_artifact_id is not null;

-- Receipts refer to exact revisions. Grouped receipts also cover later uploads
-- to an existing project without changing its Library cover.
create table project_imports (
    profile_id blob not null check (length(profile_id) = 16),
    import_id blob not null check (length(import_id) = 16),
    revision_id blob not null unique references project_file_revisions(id) check (length(revision_id) = 16),
    intent_sha256 blob check (length(intent_sha256) = 32),
    primary key (profile_id, import_id)
) strict;

create table project_grouped_imports (
    profile_id blob not null check (length(profile_id) = 16),
    import_id blob not null check (length(import_id) = 16),
    project_id blob not null references projects(id) check (length(project_id) = 16),
    intent_sha256 blob not null check (length(intent_sha256) = 32),
    entries text not null check (
        json_valid(entries) and json_type(entries) = 'array' and json_array_length(entries) between 1 and 32
    ),
    primary key (profile_id, import_id)
) strict;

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
    revision_id blob not null primary key references project_file_revisions(id) check (length(revision_id) = 16),
    embedded text not null check (json_valid(embedded)),
    discovery text check (json_valid(discovery) or discovery is null)
) strict;

-- Recording an operation after upload cannot change the saved revision.
create table project_derivations (
    revision_id blob not null primary key check (length(revision_id) = 16),
    project_id blob not null check (length(project_id) = 16),
    file_id blob not null check (length(file_id) = 16),
    tool text check (length(tool) between 1 and 120),
    settings text check (length(settings) between 1 and 1024),
    recorded_by blob not null check (length(recorded_by) = 16),
    recorded_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    on_save integer not null check (on_save in (0, 1)),
    foreign key (project_id, file_id) references project_files(project_id, id),
    foreign key (file_id, revision_id) references project_file_revisions(file_id, id),
    unique (project_id, revision_id)
) strict;

create table project_revision_inputs (
    project_id blob not null check (length(project_id) = 16),
    revision_id blob not null check (length(revision_id) = 16),
    input_file_id blob not null check (length(input_file_id) = 16),
    input_revision_id blob not null check (length(input_revision_id) = 16),
    position integer not null check (position between 1 and 32),
    primary key (revision_id, input_revision_id),
    unique (revision_id, position),
    check (revision_id <> input_revision_id),
    foreign key (project_id, revision_id) references project_derivations(project_id, revision_id),
    foreign key (project_id, input_file_id) references project_files(project_id, id),
    foreign key (input_file_id, input_revision_id) references project_file_revisions(file_id, id)
) strict;
create index revision_input_uses on project_revision_inputs(input_revision_id);

-- The join keys are BLOBs; the JSON projection uses canonical UUID strings.
create view project_revision_lineage as
select d.revision_id, d.on_save, json_object(
    'revision_ids', json((
        select nullif(json_group_array(printf('%s-%s-%s-%s-%s',
            substr(id, 1, 8), substr(id, 9, 4), substr(id, 13, 4), substr(id, 17, 4), substr(id, 21, 12)
        ) order by position), '[]')
        from (
            select lower(hex(i.input_revision_id)) as id, i.position
            from project_revision_inputs i where i.revision_id = d.revision_id
        )
    )),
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
    id blob not null primary key default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(id) = 16),
    profile_id blob not null check (length(profile_id) = 16),
    location_id blob not null check (length(location_id) = 16),
    basis text not null check (basis in ('own_design', 'permission')),
    uses text not null check ((
        json_valid(uses)
        and json_type(uses) = 'object'
        and json_extract(uses, '$.managed_storage') = 'allowed'
        and json_extract(uses, '$.editable_copy') = 'allowed'
    ) is true),
    evidence text check (json_valid(evidence) or evidence is null),
    check (basis = 'own_design' or evidence is not null)
) strict;

create table project_revision_credits (
    revision_id blob not null primary key references project_file_revisions(id) check (length(revision_id) = 16),
    attribution text not null check (json_valid(attribution)),
    review_id blob references project_usage_reviews(id) check (length(review_id) = 16)
) strict;

create view project_revision_attribution as
select c.revision_id, c.attribution,
       case when u.id is not null then json_object(
           'basis', u.basis, 'uses', json(u.uses),
           'in_scope', json(case when p.location_id=u.location_id and exists (
               select 1 from project_members m where m.project_id=p.id and m.profile_id=u.profile_id
           ) and not exists (
               select 1 from project_members m where m.project_id=p.id and m.profile_id<>u.profile_id
           ) then 'true' else 'false' end)) end as permissions
from project_revision_credits c
join project_file_revisions r on r.id=c.revision_id
join project_files f on f.id=r.file_id
join projects p on p.id=f.project_id
left join project_usage_reviews u on u.id=c.review_id;

-- The exact server-generated manifest is the baseline for future edits.
-- A new location binding needs its own publication even after moving back.
create table project_working_directories (
    project_id blob not null primary key references projects(id) check (length(project_id) = 16),
    location_revision blob not null check (length(location_revision) = 16),
    generation integer not null check (generation > 0),
    manifest blob not null check (length(manifest) between 1 and 4194304)
) strict;

-- A name absent from project.json may still be in use by an external editor.
-- Keep this ledger across moves and even when a location is unregistered.
create table project_working_paths (
    project_id blob not null references projects(id) check (length(project_id) = 16),
    path text not null,
    revision_id blob not null references project_file_revisions(id) check (length(revision_id) = 16),
    copied_to blob check (length(copied_to) = 16),
    size integer,
    sha256 text,
    location_id blob not null check (length(location_id) = 16),
    check ((copied_to is null) = (size is null) and (size is null) = (sha256 is null)),
    primary key (project_id, location_id, path)
) strict;

-- Freeze mutable organization and attribution, not storage bindings or blobs.
create table project_snapshots (
    id blob not null primary key default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(id) = 16),
    project_id blob not null references projects(id) check (length(project_id) = 16),
    generation integer not null check (generation > 0),
    created_by blob not null check (length(created_by) = 16),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    request_id blob not null check (length(request_id) = 16),
    name text not null check (length(name) between 1 and 100),
    description text check (length(description) between 1 and 2000),
    created_as_release integer not null check (created_as_release in (0, 1)),
    released_by blob check (length(released_by) = 16),
    title text not null,
    source_url text,
    creator text,
    license text,
    unique (project_id, id),
    unique (project_id, created_by, request_id)
) strict;
create unique index project_snapshot_name on project_snapshots(project_id, name collate projects_fold);

create table project_snapshot_models (
    snapshot_id blob not null check (length(snapshot_id) = 16),
    project_id blob not null check (length(project_id) = 16),
    model_id blob not null check (length(model_id) = 16),
    name text not null,
    primary key (snapshot_id, model_id),
    foreign key (project_id, snapshot_id) references project_snapshots(project_id, id),
    foreign key (project_id, model_id) references project_models(project_id, id)
) strict;

-- A snapshot never follows a derivation recorded after its capture.
create table project_snapshot_entries (
    snapshot_id blob not null check (length(snapshot_id) = 16),
    project_id blob not null check (length(project_id) = 16),
    file_id blob not null check (length(file_id) = 16),
    model_id blob check (length(model_id) = 16),
    revision_id blob not null check (length(revision_id) = 16),
    selected integer not null check (selected in (0, 1)),
    derivation_id blob check (length(derivation_id) = 16 and derivation_id = revision_id),
    primary key (snapshot_id, revision_id),
    foreign key (project_id, snapshot_id) references project_snapshots(project_id, id),
    foreign key (snapshot_id, model_id) references project_snapshot_models(snapshot_id, model_id),
    foreign key (project_id, file_id) references project_files(project_id, id),
    foreign key (file_id, revision_id) references project_file_revisions(file_id, id),
    foreign key (project_id, derivation_id) references project_derivations(project_id, revision_id)
) strict;
create unique index snapshot_selection on project_snapshot_entries(snapshot_id, file_id) where selected;
create index snapshot_protection on project_snapshot_entries(project_id, revision_id);

create view project_snapshot_summaries as
select s.id, s.project_id, s.name, s.description, s.created_by,
       s.created_at, s.generation, s.released_by is not null as release,
       (select count(*) from project_snapshot_entries e where e.snapshot_id=s.id and selected) as file_count
from project_snapshots s;

create table project_snapshot_restores (
    source_project_id blob not null check (length(source_project_id) = 16),
    snapshot_id blob not null check (length(snapshot_id) = 16),
    location_revision blob not null check (length(location_revision) = 16),
    restored_by blob not null check (length(restored_by) = 16),
    request_id blob not null check (length(request_id) = 16),
    title text not null,
    project_id blob not null unique references projects(id) check (length(project_id) = 16),
    primary key (source_project_id, restored_by, request_id),
    foreign key (source_project_id, snapshot_id) references project_snapshots(project_id, id)
) strict;

create table project_design_queues (
    profile_id blob not null primary key check (length(profile_id) = 16),
    revision blob not null default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(revision) = 16)
) strict;

-- Keep retries distinct from new requests even after removal, without keeping
-- a second copy of the original notes or link.
create table project_design_receipts (
    profile_id blob not null references project_design_queues(profile_id) check (length(profile_id) = 16),
    request_id blob not null check (length(request_id) = 16),
    id blob not null default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(id) = 16),
    fingerprint blob not null check (length(fingerprint) = 32),
    primary key (profile_id, request_id),
    unique (profile_id, id)
) strict;

create table project_designs (
    profile_id blob not null check (length(profile_id) = 16),
    id blob not null check (length(id) = 16),
    position integer not null,
    status text not null default 'active' check (status in ('active', 'set_aside', 'completed')),
    details text not null check (json_valid(details)),
    project_id blob check (length(project_id) = 16),
    model_id blob check (length(model_id) = 16),
    revision_id blob check (length(revision_id) = 16),
    snapshot_id blob check (length(snapshot_id) = 16),
    primary key (profile_id, id),
    foreign key (profile_id, id) references project_design_receipts(profile_id, id),
    -- SQLite UNIQUE is immediate. Reorders go through disjoint positions.
    unique (profile_id, position),
    check ((model_id is not null) + (revision_id is not null) + (snapshot_id is not null) <=
           case when project_id is null then 0 else 1 end)
) strict;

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
create table project_production_references (
    id blob not null primary key check (length(id) = 16),
    profile_id blob not null check (length(profile_id) = 16),
    project_id blob references projects(id) check (length(project_id) = 16),
    revision_id blob references project_file_revisions(id) check (length(revision_id) = 16),
    artifact_id blob check (length(artifact_id) = 16),
    state text not null default 'pending' check (state in ('pending', 'live', 'uncertain', 'released', 'printed')),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    changed_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    -- NULL is a whole-input hold, not a plate inferred from package order.
    plate_number integer check (plate_number between 1 and 4294967295),
    input_id blob check (length(input_id) = 16),
    input_request blob check (length(input_request) = 16),
    input_store blob check (length(input_store) = 16),
    input_generation blob check (length(input_generation) = 16),
    input_digest blob,
    input_size integer,
    foreign key (profile_id, artifact_id) references project_artifacts(profile_id, id),
    check ((revision_id is null) <> (artifact_id is null)),
    check ((project_id is null) = (revision_id is null)),
    constraint protected_loose_input check ((
        case when input_id is null then
            input_request is null and input_store is null and input_generation is null
            and input_digest is null and input_size is null
        else
            artifact_id is not null and plate_number is null
            and input_store is not null and input_generation is not null
            and length(input_digest) = 32 and input_size between 1 and 67108864
            and (input_request is not null or state in ('pending', 'released'))
        end
    ) is true)
) strict;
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
with protections as (
    select a.id, a.location_id, a.discarded_at,
           (select json_group_array(reason order by reason) from (
               select 'pinned' as reason where a.pinned
               union
               select 'library' where exists (
                   select 1 from project_file_revisions where source_artifact_id=a.id)
               union
               select case state when 'printed' then 'recorded_print'
                                 when 'uncertain' then 'unconfirmed_print'
                                 else 'print' end
               from project_production_references
               where artifact_id=a.id and state <> 'released'
           )) as reasons,
           case when a.discarded_at is not null then a.discarded_at
                else max(a.unused_since, coalesce((
                    select max(changed_at) from project_production_references
                    where artifact_id=a.id and state='released'
                ), a.unused_since)) end as base_at
    from project_artifacts a
), deadlines as (
    select *,
           -- Shift whole UTC hours and reattach the original microseconds.
           strftime('%Y-%m-%dT%H:%M:%S', substr(base_at, 1, 19),
               case when discarded_at is not null then '+168 hours' else '+720 hours' end
           ) || substr(base_at, 20) as due_at
    from protections
)
select id as artifact_id,
       case when location_id is null then 'removed'
            when reasons <> '[]' then 'kept'
            when due_at <= strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z' then 'removed'
            when discarded_at is not null then 'discarded'
            else 'unused' end as state,
       reasons,
       case when reasons = '[]' then due_at end as removes_at
from deadlines;
