-- Zero keeps the camera's original frame rate for existing and new profiles.
alter table profiles
    add column camera_max_fps smallint not null default 0
        check (camera_max_fps in (0, 1, 2, 5, 10, 15));
