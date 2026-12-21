-- Old rows with no URL include people who explicitly forgot a camera.
-- Discover their choices, but do not start sharing video on upgrade.
alter table printers
    add column camera_source text not null default 'disabled',
    add column automatic_camera text,
    add column webcams jsonb,
    add column webcam_revision uuid not null default gen_random_uuid();

-- camera_url remains the private manual override. The discovery report
-- also contains private URLs; neither is serialized into the printer API.
