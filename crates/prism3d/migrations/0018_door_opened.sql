-- When the door of a printer with a door sensor opened during its current job (#89). Cleared
-- when the door closes or the job ends.
alter table printers add column door_opened_at timestamptz;
