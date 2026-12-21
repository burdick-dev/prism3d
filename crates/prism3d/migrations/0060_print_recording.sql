-- One workshop policy, owned by the printer service. Each observed job
-- snapshots it; changing settings never reclassifies an earlier attempt.
create type print_threshold as enum ('acceptance', 'first_flow', 'completion');
create table print_recording_policy (
    singleton boolean primary key default true check (singleton),
    threshold print_threshold not null default 'first_flow',
    revision uuid not null default gen_random_uuid()
);
insert into print_recording_policy default values;

-- jobs and job_events are the operational journal. They must still include
-- early cancellations for recovery, diagnostics and filament settlement.
-- Leave legacy observations alone: their flow evidence is unknown.
alter table jobs
    add column recording_threshold print_threshold,
    add column recorded_at timestamptz,
    add column observed_printer_id uuid,
    add column observed_binding uuid,
    add check (recorded_at is null or
        (recording_threshold is not null and observed_printer_id is not null));

create index jobs_ended_identity on jobs (printer_id, printer_job_id)
    where ended_at is not null and printer_job_id is not null;

-- One history entry per qualifying physical job, even if its verified
-- dispatch link arrives after first flow. External jobs have no project
-- identity. The printer's historical identity survives its removal.
create view recorded_prints as
select j.id, j.observed_printer_id as printer_id, j.printer_name, j.printer_job_id,
       j.name, j.started_at, j.ended_at, j.recording_threshold, j.recorded_at,
       j.dispatch_review_id, b.job_id as production_job_id, b.request_id,
       r.submission_id, b.artifact_id, b.original_sha256, b.operator_id
from jobs j
left join production_bed_reviews b on b.id=j.dispatch_review_id
left join production_requests r on r.id=b.request_id
where j.recorded_at is not null;
