-- A job the printer service saw a printer run (#7, ADR 0007 amendment 2). A job keeps its name,
-- the printer's own id for it, and when it started and ended. Removing a printer unlinks its
-- jobs instead of deleting them, so each keeps the printer's name.

alter table jobs
    add column name text,
    add column printer_job_id text,
    add column printer_name text,
    add column started_at timestamptz not null default now(),
    add column ended_at timestamptz;

alter table jobs alter column printer_id drop not null;
alter table jobs drop constraint jobs_printer_id_fkey;
alter table jobs
    add constraint jobs_printer_id_fkey
    foreign key (printer_id) references printers (id) on delete set null;

create index jobs_printer_id_idx on jobs (printer_id);
-- A printer runs one job at a time.
create unique index jobs_one_open_per_printer on jobs (printer_id) where ended_at is null;

-- Stopped is a job a person cancelled; failed is one the printer ended on an error.
alter table job_events drop constraint job_events_kind_check;
alter table job_events
    add constraint job_events_kind_check
    check (kind in ('started', 'paused', 'resumed', 'stopped', 'failed', 'finished', 'filament_used'));
