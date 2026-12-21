-- Only the actual start response can supply this evidence. A manual
-- reconciliation of a lost reply must not claim an unrelated observation.
alter table production_start_authorizations
    add column sending_at timestamptz,
    add column acknowledged_at timestamptz,
    add column expected_printer_job text,
    add column original_size bigint,
    add check (num_nonnulls(acknowledged_at,expected_printer_job,original_size) in (0,3)),
    add check (sending_at is null or
        (attempted_at is not null and sending_at >= attempted_at and sending_at < expires_at)),
    add check (acknowledged_at is null or
        (result is not distinct from 'started' and attempted_at is not null
         and sending_at is not null and acknowledged_at >= sending_at and original_size > 0));

-- One observation for an acknowledged attempt. The exact plate, printer
-- revision, submitter and tool mapping remain in the immutable review.
alter table jobs add column dispatch_review_id uuid unique
    references production_start_authorizations(review_id);
