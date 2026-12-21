-- Camera URLs may contain credentials. Only the relay reads the full values.
alter table printers
    add column camera_kind text not null default 'auto'
        check (camera_kind in ('auto', 'mjpeg', 'snapshot')),
    add column snapshot_url text,
    -- Changing a separate still must not restart an active video.
    add column camera_revision uuid not null default gen_random_uuid(),
    add column still_revision uuid not null default gen_random_uuid(),
    add check (camera_url is not null or camera_kind = 'auto'),
    add check (camera_kind <> 'snapshot' or snapshot_url is null);
