-- What is on a printer's plate after a job: when the job ended, if Prism3D saw it end, and whether
-- a person has said the plate is clear since. A new job resets both.

alter table printers add column job_ended_at timestamptz;
alter table printers add column plate_cleared boolean not null default false;
