-- An error a printer raised during a job (#89): Prism3D's message for it, its level then, and the
-- printer's own code or words. Each is written once per job, when Prism3D first sees it.

alter table job_events
    add column message text,
    add column level text check (level in ('info', 'check', 'act', 'stop')),
    add column code text,
    add column said text;

alter table job_events drop constraint job_events_kind_check;
alter table job_events
    add constraint job_events_kind_check
    check (kind in ('started', 'paused', 'resumed', 'stopped', 'failed', 'finished', 'filament_used', 'error'));

alter table job_events
    add constraint job_events_error check (
        (kind = 'error' and message is not null and level is not null)
        or (kind <> 'error' and message is null and level is null and code is null and said is null)
    );

-- The errors a printer last reported, read from the same answer as its job state. A poll it does
-- not answer keeps them.
alter table printers add column errors jsonb;
