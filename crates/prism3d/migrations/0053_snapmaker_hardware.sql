-- A local observation, not a cloud binding or permission. Do not use the
-- Bambu serial or the Prusa identity namespace for a Snapmaker printer.
alter table printers add column snapmaker_hardware bytea
    check (snapmaker_hardware is null or octet_length(snapmaker_hardware) = 32);
