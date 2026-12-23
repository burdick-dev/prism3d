-- Keep old rows intact until the fresh owner baselines (#539), but do not
-- tie Machines' operational journal or physical print history to them.
alter table jobs drop constraint jobs_dispatch_review_id_fkey;

drop view recorded_prints;
create view recorded_prints as
select id, observed_printer_id as printer_id, printer_name, printer_job_id,
       name, started_at, ended_at, recording_threshold, recorded_at
from jobs where recorded_at is not null;
