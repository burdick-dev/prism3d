-- A bed check never creates a print request. Spend the operator's separate
-- confirmation before probing, so a delayed retry cannot confirm later.
alter table production_bed_reviews
    add column start_requested_at timestamptz check (start_requested_at is null or cleared_at is not null),
    add unique (job_id, id);

-- The review is the immutable selection: request and job holds, artifact,
-- digest, printer binding, transfer, tool, material, surface and operator.
create type production_start_result as enum ('started', 'not_started');
create table production_start_authorizations (
    review_id uuid primary key,
    job_id uuid not null,
    foreign key (job_id, review_id) references production_bed_reviews(job_id, id),
    confirmed_at timestamptz not null,
    expires_at timestamptz not null,
    claimed_at timestamptz,
    attempted_at timestamptz,
    result production_start_result,
    reconciled_at timestamptz,
    check (confirmed_at < expires_at and expires_at <= confirmed_at + interval '30 seconds'),
    check (claimed_at is null or (confirmed_at <= claimed_at and claimed_at < expires_at)),
    check (attempted_at is null or
           (claimed_at is not null and claimed_at <= attempted_at and attempted_at < expires_at)),
    check ((reconciled_at is null) = (result is null)),
    check (result is null or attempted_at is not null)
);

-- A fresh review can replace an unused instruction, never a possible start.
create unique index production_one_start_per_job on production_start_authorizations(job_id)
    where attempted_at is not null;
