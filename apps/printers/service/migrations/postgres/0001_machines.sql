-- Equipment, observations, and operator-facing settings owned by Machines.
create table printers (
    id uuid primary key,
    name text not null check (length(btrim(name)) > 0),
    place_id uuid,
    created_at timestamptz not null default now(),
    protocol text not null default 'moonraker',
    address text,
    access_token text,
    status text,
    job_state text,
    job_name text,
    job_progress double precision,
    nozzle_temp double precision,
    bed_temp double precision,
    model text,
    toolheads jsonb,
    chamber_temp double precision,
    print_duration double precision,
    slots jsonb,
    light_on boolean,
    access_user text,
    serial text,
    remaining_seconds double precision,
    details jsonb,
    camera_url text,
    job_ended_at timestamptz,
    plate_cleared boolean not null default false,
    seen_at timestamptz,
    offline_since timestamptz,
    back_at timestamptz,
    paused_at timestamptz,
    resumed_at timestamptz,
    errors jsonb,
    door_opened_at timestamptz,
    location text,
    connection_revision uuid not null default gen_random_uuid(),
    developer_mode text not null default 'unverified',
    bambu_manual boolean not null default false,
    bambu_observation_version bigint not null default 0,
    prusa_hardware bytea,
    snapmaker_hardware bytea check (octet_length(snapmaker_hardware) = 32),
    camera_source text not null default 'disabled',
    automatic_camera text,
    webcams jsonb,
    webcam_revision uuid not null default gen_random_uuid(),
    bed_revision uuid not null default gen_random_uuid(),
    camera_kind text not null default 'auto' check (camera_kind in ('auto', 'mjpeg', 'snapshot')),
    snapshot_url text,
    camera_revision uuid not null default gen_random_uuid(),
    still_revision uuid not null default gen_random_uuid(),
    camera_rotation smallint check (camera_rotation in (0, 90, 180, 270)),
    timelapse_mode text not null default 'off' check (timelapse_mode in ('off', 'layers', 'bambu')),
    plate_check_revision uuid not null default gen_random_uuid(),
    plate_check_area jsonb,
    pre_print_enabled boolean not null default false,
    preparation_job uuid,
    preparation_result text check (preparation_result in
        ('checking', 'match', 'change', 'lighting', 'alignment', 'proportions', 'unavailable')),
    placement_revision uuid not null default gen_random_uuid(),
    constraint printers_protocol check (protocol in ('moonraker', 'prusalink', 'bambu')),
    constraint printers_connection check (access_token is null or address is not null),
    constraint bambu_developer_mode check (
        developer_mode in ('on', 'off', 'unverified')
        and (not bambu_manual or (protocol = 'bambu' and developer_mode = 'unverified'))
    ),
    check (camera_url is not null or camera_kind = 'auto'),
    check (camera_kind <> 'snapshot' or snapshot_url is null)
);

-- The Host admits the profile. Machines stores preferences by opaque profile ID.
create table machine_profile_preferences (
    profile_id uuid primary key,
    fleet_default_view text not null default 'cards'
        check (fleet_default_view in ('cards', 'compact', 'cameras')),
    camera_live_feeds text not null default 'all'
        check (camera_live_feeds in ('all', 'limited', 'paused')),
    camera_max_live_feeds smallint not null default 2
        check (camera_max_live_feeds between 1 and 16),
    camera_snapshot_interval_seconds smallint not null default 10
        check (camera_snapshot_interval_seconds in (5, 10, 15, 30, 60, 120)),
    camera_show_without_camera boolean not null default true,
    camera_max_fps smallint not null default 0
        check (camera_max_fps in (0, 1, 2, 5, 10, 15))
);

-- The Host fences source changes. Devices are scoped to one source identity,
-- which survives credential rotation but does not survive address replacement.
create table printer_power_bindings (
    printer_id uuid primary key,
    revision uuid not null,
    source_id uuid not null,
    device_id text not null,
    device_name text not null,
    plug_state text,
    power text,
    energy text,
    constraint printer_power_bindings_printer_fk
        foreign key (printer_id) references printers (id) on delete cascade,
    check (plug_state is not null or power is not null or energy is not null)
);
create index printer_power_bindings_source on printer_power_bindings (source_id);

-- Samples are owner-local until a release registers a separate Observations owner.
create table readings (
    printer_id uuid not null references printers (id) on delete cascade,
    at timestamptz not null,
    series text not null,
    value double precision not null,
    target double precision,
    primary key (printer_id, series, at)
);
create index readings_printer_at_idx on readings (printer_id, at);

-- Jobs are the operational journal, including attempts that never qualify as
-- recorded prints. Removing a printer leaves its historical job facts intact.
create type print_threshold as enum ('acceptance', 'first_flow', 'completion');
create table print_recording_policy (
    singleton boolean primary key default true check (singleton),
    threshold print_threshold not null default 'first_flow',
    revision uuid not null default gen_random_uuid()
);
insert into print_recording_policy default values;

create table jobs (
    id uuid primary key,
    printer_id uuid references printers (id) on delete set null,
    created_at timestamptz not null default now(),
    name text,
    printer_job_id text,
    printer_name text,
    started_at timestamptz not null default now(),
    ended_at timestamptz,
    recording_threshold print_threshold,
    recorded_at timestamptz,
    observed_printer_id uuid,
    observed_binding uuid,
    usage_progress double precision check (usage_progress between 0 and 1),
    print_position bigint check (print_position > 0),
    check (recorded_at is null or
        (recording_threshold is not null and observed_printer_id is not null))
);
create index jobs_printer_id_idx on jobs (printer_id);
create unique index jobs_one_open_per_printer on jobs (printer_id) where ended_at is null;
create index jobs_ended_identity on jobs (printer_id, printer_job_id)
    where ended_at is not null and printer_job_id is not null;
create unique index jobs_print_position on jobs (print_position) where print_position is not null;

create table job_events (
    id uuid primary key,
    job_id uuid not null references jobs (id),
    kind text not null check (
        kind in ('started', 'paused', 'resumed', 'stopped', 'failed', 'finished', 'filament_used', 'error')
    ),
    occurred_at timestamptz not null,
    spool_id uuid,
    weight_grams numeric(12, 3),
    created_at timestamptz not null default now(),
    message text,
    level text check (level in ('info', 'check', 'act', 'stop')),
    code text,
    said text,
    constraint job_events_filament_used check (
        (kind = 'filament_used' and spool_id is not null and weight_grams is not null and weight_grams > 0)
        or (kind <> 'filament_used' and spool_id is null and weight_grams is null)
    ),
    constraint job_events_error check (
        (kind = 'error' and message is not null and level is not null)
        or (kind <> 'error' and message is null and level is null and code is null and said is null)
    )
);
create index job_events_job_id_idx on job_events (job_id);

create view recorded_prints as
select id, observed_printer_id as printer_id, printer_name, printer_job_id,
       name, started_at, ended_at, recording_threshold, recorded_at
from jobs where recorded_at is not null;

create table machines_print_stream (
    singleton boolean primary key default true check (singleton),
    source uuid not null default gen_random_uuid(),
    generation uuid not null default gen_random_uuid(),
    tail bigint not null default 0 check (tail >= 0)
);
insert into machines_print_stream default values;

create function order_qualified_print() returns trigger language plpgsql as $$
begin
    if old.print_position is not null then
        -- An existing position always denotes the same immutable observation.
        if row(new.id, new.observed_printer_id, new.observed_binding, new.recorded_at,
               new.recording_threshold, new.print_position)
           is distinct from
           row(old.id, old.observed_printer_id, old.observed_binding, old.recorded_at,
               old.recording_threshold, old.print_position) then
            raise exception 'qualified print evidence is immutable';
        end if;
        return new;
    end if;
    if new.print_position is not null then
        raise exception 'print positions are assigned by Machines when a job qualifies';
    end if;
    -- Without an exact observed machine binding a job can be recorded, but
    -- cannot enter the v1 feed. OLD is null on first qualification by insert.
    if old.recorded_at is null and new.recorded_at is not null
       and new.observed_binding is not null then
        -- Hold the tail through commit so a later commit cannot jump past it.
        update machines_print_stream set tail = tail + 1 where singleton
        returning tail into strict new.print_position;
    end if;
    return new;
end
$$;

create trigger jobs_order_qualified_print before insert or update of
    id, recorded_at, recording_threshold, observed_printer_id, observed_binding, print_position
on jobs for each row execute function order_qualified_print();

-- A holder key names a position on the printer, not a Filament spool or place.
create table printer_positions (
    printer_id uuid not null references printers (id) on delete cascade,
    holder text not null,
    unit_id integer,
    unit_serial text,
    unit_model text,
    label text,
    position integer not null check (position > 0),
    attached boolean not null default true,
    loaded boolean not null default false,
    material text,
    color text,
    brand text,
    product text,
    tag_kind text,
    tag text,
    seen_at timestamptz not null default now(),
    note text,
    remaining double precision,
    unreported boolean not null default false,
    placement_revision uuid not null default gen_random_uuid(),
    topology_revision uuid not null default gen_random_uuid(),
    ambiguous_tag boolean not null default false,
    ambiguous_holder boolean not null default false,
    report_lost boolean not null default false,
    occupancy_at timestamptz,
    occupancy_recorded boolean not null default false,
    primary key (printer_id, holder, position),
    check ((unit_id is null) = (label is not null)),
    check ((tag_kind is null) = (tag is null))
);

-- The material and usage streams serialize sequence allocation at the tail.
create table machine_material_stream (
    singleton boolean primary key default true check (singleton),
    source uuid not null default gen_random_uuid(),
    generation uuid not null default gen_random_uuid(),
    tail bigint not null default 0,
    floor bigint not null default 0,
    check (floor >= 0 and tail >= floor)
);
insert into machine_material_stream default values;

create table machine_material_changes (
    position bigint primary key check (position > 0),
    record_version smallint not null default 1,
    first_seen_committed_at timestamptz,
    fact jsonb not null
);
create index machine_material_changes_unconfirmed
    on machine_material_changes (position) where first_seen_committed_at is null;

-- Revisions survive A -> B -> A. Notes and remaining percentages are
-- display-only unless the note flags possible occupancy of an external holder.
create function advance_machine_placement_revision() returns trigger
language plpgsql as $$
begin
    if (old.connection_revision, old.model, old.protocol, old.address,
        old.status is null, old.status is not distinct from 'unavailable')
        is distinct from
       (new.connection_revision, new.model, new.protocol, new.address,
        new.status is null, new.status is not distinct from 'unavailable')
    then
        new.placement_revision := gen_random_uuid();
    end if;
    return new;
end
$$;

create trigger machines_placement_revision
    before update on printers
    for each row execute function advance_machine_placement_revision();

create function advance_slot_placement_revision() returns trigger
language plpgsql as $$
begin
    if (old.unit_id, old.unit_serial, old.attached, old.ambiguous_holder) is distinct from
       (new.unit_id, new.unit_serial, new.attached, new.ambiguous_holder) then
        new.topology_revision := gen_random_uuid();
    end if;
    if (old.unit_id, old.unit_serial, old.attached, old.loaded, old.unreported,
        old.material, old.color, old.brand, old.product, old.tag_kind, old.tag, old.ambiguous_tag,
        old.ambiguous_holder, old.report_lost, old.note is not distinct from 'may_be_on_external_holder')
        is distinct from
       (new.unit_id, new.unit_serial, new.attached, new.loaded, new.unreported,
        new.material, new.color, new.brand, new.product, new.tag_kind, new.tag, new.ambiguous_tag,
        new.ambiguous_holder, new.report_lost, new.note is not distinct from 'may_be_on_external_holder')
    then
        new.placement_revision := gen_random_uuid();
    end if;
    return new;
end
$$;

create trigger slots_placement_revision
    before update on printer_positions
    for each row execute function advance_slot_placement_revision();

create table job_usage (
    job_id uuid not null references jobs (id) on delete cascade,
    printer_id uuid references printers (id) on delete set null,
    holder text not null,
    unit_id integer,
    unit_serial text,
    position integer not null check (position > 0),
    tag_kind text,
    tag text,
    percent_at_start double precision check (percent_at_start between 0 and 100),
    percent_now double precision check (percent_now between 0 and 100),
    fed boolean not null default false,
    slicer_grams double precision check (slicer_grams >= 0),
    progress double precision check (progress between 0 and 1),
    updated_at timestamptz not null default now(),
    primary key (job_id, holder, position),
    check ((tag_kind is null) = (tag is null)),
    check ((percent_at_start is null) = (percent_now is null))
);

create table job_usage_evidence (
    job_id uuid primary key references jobs (id) on delete cascade,
    evidence jsonb not null
);

create table machines_usage_stream (
    singleton boolean primary key default true check (singleton),
    source uuid not null default gen_random_uuid(),
    generation uuid not null default gen_random_uuid(),
    floor bigint not null default 0 check (floor >= 0),
    tail bigint not null default 0 check (tail >= floor)
);
insert into machines_usage_stream default values;

create table machines_usage_changes (
    position bigint primary key check (position > 0),
    record_version integer not null check (record_version between 1 and 65535),
    payload jsonb not null,
    -- Set when a separate transaction has verified the position is committed.
    first_visible_at timestamptz
);
create index machines_usage_unstamped on machines_usage_changes (position)
    where first_visible_at is null;

create table ams_drying_runs (
    id uuid primary key,
    printer_id uuid references printers (id) on delete set null,
    holder text not null,
    unit_id integer,
    unit_serial text,
    unit_name text not null,
    started_at timestamptz not null,
    ended_at timestamptz,
    temperature_celsius integer check (temperature_celsius > 0),
    updated_at timestamptz not null default now(),
    check (ended_at is null or ended_at >= started_at)
);
create unique index ams_drying_runs_open on ams_drying_runs (printer_id, holder)
    where ended_at is null;

create table ams_drying_spots (
    id uuid primary key,
    run_id uuid not null references ams_drying_runs (id) on delete cascade,
    position integer not null check (position > 0),
    present_from timestamptz not null,
    present_until timestamptz,
    tag_kind text,
    tag text,
    material text,
    color text,
    temperature_celsius integer check (temperature_celsius > 0),
    last_confirmed_at timestamptz,
    uncertain boolean not null default false,
    material_revision bigint not null default 0,
    check (present_until is null or present_until >= present_from),
    check ((tag_kind is null) = (tag is null))
);
create index ams_drying_spots_run on ams_drying_spots (run_id);

-- Local notifications contain IDs, not equipment data, and go out on commit.
create function notify_printer_change(kind text, id uuid) returns void
language sql volatile as $$
    select pg_notify('printer_changes', kind || ':' || id::text);
$$;

create function printer_changed() returns trigger language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform notify_printer_change('printer', coalesce(new.id, old.id));
    return null;
end
$$;

create trigger printers_changed after insert or update or delete on printers
    for each row execute function printer_changed();

create function printer_job_changed() returns trigger language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform notify_printer_change('printer', coalesce(new.printer_id, old.printer_id));
    return null;
end
$$;

create trigger printer_jobs_changed after insert or update or delete on jobs
    for each row execute function printer_job_changed();

create function printer_sampled() returns trigger language plpgsql as $$
begin
    perform notify_printer_change('sampled', printer_id) from (select distinct printer_id from added) printers;
    return null;
end
$$;

create trigger readings_sampled after insert on readings referencing new table as added
    for each statement execute function printer_sampled();

create function printer_readings_removed() returns trigger language plpgsql as $$
begin
    perform notify_printer_change('sampled', printer_id) from (select distinct printer_id from removed) printers;
    return null;
end
$$;

create trigger readings_removed after delete on readings referencing old table as removed
    for each statement execute function printer_readings_removed();

-- Returning to standby does not restore an earlier physical bed check.
create function change_bed_revision() returns trigger language plpgsql as $$
begin
    new.bed_revision := gen_random_uuid();
    return new;
end
$$;

create trigger printer_bed_changed before update on printers
    for each row when (
        old.status is distinct from new.status or
        old.job_state is distinct from new.job_state or
        old.connection_revision is distinct from new.connection_revision or
        old.snapmaker_hardware is distinct from new.snapmaker_hardware
    ) execute function change_bed_revision();

-- Advisory calibration never authorizes a start.
create table plate_references (
    id uuid primary key default gen_random_uuid(),
    printer_id uuid not null references printers(id) on delete cascade,
    name text not null check (length(name) between 1 and 40),
    image bytea not null check (octet_length(image) between 1 and 1048576)
);
create index plate_references_printer on plate_references (printer_id);

create function reset_plate_check() returns trigger language plpgsql as $$
begin
    new.plate_check_revision := gen_random_uuid();
    new.plate_check_area := null;
    delete from plate_references where printer_id = old.id;
    return new;
end
$$;

create trigger reset_plate_camera before update on printers
    for each row when (
        (old.address, old.serial, old.model) is distinct from (new.address, new.serial, new.model) or
        old.still_revision is distinct from new.still_revision or
        coalesce(old.camera_rotation, 0) <> coalesce(new.camera_rotation, 0)
    ) execute function reset_plate_check();

-- Runs after reset_plate_camera. A result belongs to one uninterrupted preparation.
create function reset_pre_print_check() returns trigger language plpgsql as $$
begin
    if new.plate_check_area is null then
        new.pre_print_enabled := false;
    end if;
    if new.preparation_job is null
       or (old.plate_check_revision, old.connection_revision, old.job_name)
          is distinct from (new.plate_check_revision, new.connection_revision, new.job_name)
       or (new.pre_print_enabled, new.status, new.job_state, new.details->>'layer')
          is distinct from (true, 'connected', 'printing', '0')
       or new.details->>'preparing' is null then
        new.preparation_job := null;
        new.preparation_result := null;
    end if;
    return new;
end
$$;

create trigger reset_pre_print before update on printers
    for each row when (new.pre_print_enabled or old.preparation_job is not null)
    execute function reset_pre_print_check();

create table overlay_tokens (
    id uuid primary key,
    printer_id uuid not null references printers (id) on delete cascade,
    connection_revision uuid not null,
    token_hash bytea not null unique check (octet_length(token_hash) = 32),
    label text not null check (length(btrim(label)) between 1 and 60),
    fields text[] not null,
    video_key bytea check (octet_length(video_key) = 32),
    video_revision uuid,
    created_at timestamptz not null default now(),
    expires_at timestamptz not null,
    revoked boolean not null default false,
    check ((video_key is null) = (video_revision is null)),
    check (cardinality(fields) > 0 or video_key is not null)
);
create index overlay_tokens_printer on overlay_tokens (printer_id);

-- Camera recordings survive removal of the printer alongside its job journal.
create table timelapses (
    id uuid primary key default gen_random_uuid(),
    job_id uuid not null references jobs (id) on delete cascade,
    printer_id uuid not null,
    printer_name text not null,
    name text not null,
    kind text not null check (kind in ('layers', 'bambu', 'edited')),
    created_at timestamptz not null default now(),
    state text not null check (state in ('capturing', 'processing', 'review', 'ready', 'failed')),
    error text,
    layers integer,
    duration double precision,
    video bytea check (octet_length(video) between 1 and 134217728),
    still_revision uuid,
    rotation smallint not null default 0,
    frame_bytes bigint not null default 0,
    incomplete boolean not null default false,
    revision uuid not null default gen_random_uuid(),
    confirmed_end boolean not null default false,
    baseline jsonb,
    choices jsonb not null default '[]',
    selected_file jsonb,
    available_at timestamptz not null default now(),
    attempts integer not null default 0
);
create unique index timelapse_original on timelapses (job_id) where kind <> 'edited';
create index timelapse_work on timelapses (available_at) where state in ('capturing', 'processing');
alter table timelapses alter column video set storage external;

create table timelapse_frames (
    clip_id uuid not null references timelapses (id) on delete cascade,
    layer integer not null check (layer > 0),
    jpeg bytea not null check (octet_length(jpeg) between 1 and 8388608),
    primary key (clip_id, layer)
);
alter table timelapse_frames alter column jpeg set storage external;

create table timelapse_renders (
    id uuid primary key default gen_random_uuid(),
    clip_id uuid not null unique references timelapses (id) on delete cascade,
    created_at timestamptz not null default now(),
    state text not null check (state in ('queued', 'running', 'failed')),
    progress integer not null default 0 check (progress between 0 and 100),
    error text,
    start_seconds double precision not null default 0,
    end_seconds double precision not null default 1,
    speed double precision not null default 1,
    volume integer not null default 100,
    replace_original boolean not null default false,
    music bytea check (octet_length(music) between 1 and 16777216)
);

-- Prusa Connect belongs to Machines. The checked profile ID is external;
-- grant rotation, account deletion and snapshot lifetimes are owner-local.
create table ai_settings_key_check (
    only_row boolean primary key default true check (only_row),
    sealed bytea not null
);

create table prusa_clients (
    redirect_uri text primary key,
    client_id text not null
);

create table prusa_accounts (
    profile_id uuid not null,
    id uuid not null,
    name text not null check (length(btrim(name)) between 1 and 60),
    subject_hash bytea not null check (octet_length(subject_hash) = 32),
    revision uuid not null,
    sealed_grant bytea,
    checked_at timestamptz not null default now(),
    verified_check uuid,
    check_id uuid,
    check_until timestamptz,
    poll_retry_at timestamptz,
    poll_failures integer not null default 0,
    primary key (profile_id, id),
    unique (profile_id, subject_hash),
    check ((check_id is null) = (check_until is null))
);
create unique index prusa_account_name on prusa_accounts (profile_id, lower(name));

create table prusa_printers (
    profile_id uuid not null,
    account_id uuid not null,
    verified_revision uuid not null,
    id uuid primary key,
    organization_id text not null,
    provider_id text not null,
    hardware bytea,
    name text not null,
    location text,
    model text,
    online boolean,
    state text,
    checked_at timestamptz not null default now(),
    telemetry jsonb,
    buddy_camera_id uuid unique,
    buddy_camera_ip text,
    poll_retry_at timestamptz,
    observed_at timestamptz,
    cloud_snapshots boolean not null default true,
    foreign key (profile_id, account_id) references prusa_accounts (profile_id, id) on delete cascade,
    unique (profile_id, account_id, organization_id, provider_id),
    unique (profile_id, account_id, hardware),
    check ((buddy_camera_id is null) = (buddy_camera_ip is null)),
    check (buddy_camera_ip = host(buddy_camera_ip::inet) and (
        buddy_camera_ip::inet <<= inet '10.0.0.0/8' or
        buddy_camera_ip::inet <<= inet '172.16.0.0/12' or
        buddy_camera_ip::inet <<= inet '192.168.0.0/16'
    ))
);

create table prusa_sign_ins (
    profile_id uuid primary key,
    replacing uuid,
    attempt_hash bytea not null,
    attempt_until timestamptz not null,
    sealed_attempt bytea,
    foreign key (profile_id, replacing) references prusa_accounts (profile_id, id) on delete cascade
);

-- Reconsent may restore the printer's labels but cannot restore its LAN target.
create function forget_prusa_cameras() returns trigger language plpgsql as $$
begin
    update prusa_printers set buddy_camera_id = null, buddy_camera_ip = null
    where profile_id = old.profile_id and account_id = old.id and buddy_camera_id is not null;
    return null;
end
$$;

create trigger prusa_grant_changed
    after update of revision, sealed_grant on prusa_accounts
    for each row when (old.revision <> new.revision or new.sealed_grant is null)
    execute function forget_prusa_cameras();

-- An ambiguous hardware match is not a healthy local connection.
create view prusa_local_matches as
select id, connection_revision, prusa_hardware, status, seen_at
from (
    select id, connection_revision, prusa_hardware, status, seen_at,
           count(*) over (partition by prusa_hardware) as matches
    from printers
    where protocol = 'prusalink' and address is not null and prusa_hardware is not null
) reported
where matches = 1;

-- A local reading newer than the snapshot gets one immediate fallback
-- check after losing the connection, still subject to failure backoff.
create view prusa_fallback_due as
select p.profile_id, p.account_id, p.verified_revision, p.id, p.checked_at,
       p.provider_id, p.organization_id, p.hardware
from prusa_printers p
left join prusa_local_matches l on l.prusa_hardware = p.hardware
where (p.poll_retry_at is null or p.poll_retry_at <= now())
  and l.status is distinct from 'connected'
  and (
      p.checked_at + case
          when p.online is false or upper(p.state) = 'OFFLINE' then interval '10 minutes'
          when upper(p.state) = 'PRINTING' then interval '30 seconds'
          when upper(p.state) in ('PAUSED','ATTENTION','ERROR','FAILED','STOPPED','FINISHED')
              then interval '60 seconds'
          else interval '5 minutes'
      end <= now()
      or l.seen_at > p.checked_at
  );

-- A healthy match can supplement an actual PrusaLink report, not a setup probe.
create view prusa_poll_due as
select f.*, false as supplement from prusa_fallback_due f
union all
select p.profile_id, p.account_id, p.verified_revision, p.id, p.checked_at,
       p.provider_id, p.organization_id, p.hardware, true as supplement
from prusa_printers p
join prusa_local_matches l on l.prusa_hardware = p.hardware
join printers s on s.id = l.id
where (p.poll_retry_at is null or p.poll_retry_at <= now())
  and l.status = 'connected' and l.seen_at is not null
  -- A provider limit aborts the batch. Publish fallback before optional detail.
  and not exists (
      select from prusa_fallback_due f
      where f.profile_id = p.profile_id and f.account_id = p.account_id
        and f.verified_revision = p.verified_revision
  )
  and s.job_state in ('printing','paused','standby','complete','cancelled','error')
  and p.checked_at + case
      when s.bed_temp is not null and s.details->>'bed_target' is not null
       and s.toolheads->0->>'temperature' is not null and s.toolheads->0->>'target' is not null
       and (s.job_state not in ('printing','paused')
            or (s.job_progress is not null and s.remaining_seconds is not null))
          then interval '24 hours'
      when p.online is false or upper(p.state) = 'OFFLINE' then interval '10 minutes'
      when s.job_state = 'printing' then interval '30 seconds'
      when s.job_state = 'paused' then interval '60 seconds'
      else interval '5 minutes'
  end <= now();

-- Eligibility and demand differ: a poll still checks eligibility while it holds the lease.
create function prusa_poll_ready(a prusa_accounts) returns boolean
language sql stable as $$
    select ((a).check_id is null or (a).check_until < now())
       and ((a).poll_retry_at is null or (a).poll_retry_at <= now())
$$;
