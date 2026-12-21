-- NULL follows the camera's reported rotation; zero explicitly overrides it.
alter table printers
    add column camera_rotation smallint check (camera_rotation in (0, 90, 180, 270));
