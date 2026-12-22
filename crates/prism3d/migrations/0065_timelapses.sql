-- Camera recordings belong to the printer's job journal, not to a project
-- or to the lifetime of a live printer session.
alter table printers add column timelapse_mode text not null default 'off'
    check (timelapse_mode in ('off', 'layers', 'bambu'));

create table timelapses (
    id uuid primary key default gen_random_uuid(),
    job_id uuid not null references jobs(id) on delete cascade,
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
create unique index timelapse_original on timelapses(job_id) where kind <> 'edited';
create index timelapse_work on timelapses(available_at) where state in ('capturing', 'processing');
alter table timelapses alter column video set storage external;

create table timelapse_frames (
    clip_id uuid not null references timelapses(id) on delete cascade,
    layer integer not null check (layer > 0),
    jpeg bytea not null check (octet_length(jpeg) between 1 and 8388608),
    primary key (clip_id, layer)
);
alter table timelapse_frames alter column jpeg set storage external;

-- A queued edit never modifies the source. Only a successful render still
-- owning this row can publish, atomically with removing the pending edit.
create table timelapse_renders (
    id uuid primary key default gen_random_uuid(),
    clip_id uuid not null unique references timelapses(id) on delete cascade,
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
