-- Camera URLs may contain credentials. Only the relay reads the full values.
alter table printers
    add column camera_kind text not null default 'auto'
        check (camera_kind in ('auto', 'mjpeg', 'snapshot')),
    add column snapshot_url text,
    add check (camera_url is not null or camera_kind = 'auto'),
    add check (camera_kind <> 'snapshot' or snapshot_url is null);
