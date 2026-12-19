-- Extend the fleet view without changing any existing profile's choice.
alter table profiles
    drop constraint profiles_fleet_default_view_check,
    add constraint profiles_fleet_default_view_check
        check (fleet_default_view in ('cards', 'compact', 'cameras')),
    add column camera_live_feeds text not null default 'all'
        check (camera_live_feeds in ('all', 'limited', 'paused')),
    add column camera_max_live_feeds smallint not null default 2
        check (camera_max_live_feeds between 1 and 16),
    add column camera_snapshot_interval_seconds smallint not null default 10
        check (camera_snapshot_interval_seconds in (5, 10, 15, 30, 60, 120)),
    add column camera_show_without_camera boolean not null default true;
