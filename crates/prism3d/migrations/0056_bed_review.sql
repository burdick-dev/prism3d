-- Returning to standby does not restore an earlier physical bed check.
alter table printers add column bed_revision uuid not null default gen_random_uuid();

create function change_bed_revision() returns trigger language plpgsql as $$
begin
    new.bed_revision := gen_random_uuid();
    return new;
end
$$;

create trigger printer_bed_changed before update on printers
    for each row when (
        old.status is distinct from new.status or
        old.job_state is distinct from new.job_state or
        old.connection_revision is distinct from new.connection_revision or
        old.snapmaker_hardware is distinct from new.snapmaker_hardware
    ) execute function change_bed_revision();

-- Evidence of a person's inspection, never an instruction to the printer.
-- Retain earlier decisions, but only the newest review can be answered.
create table production_bed_reviews (
    id uuid primary key default gen_random_uuid(),
    job_id uuid not null,
    request_id uuid not null,
    foreign key (request_id,job_id) references production_jobs(request_id,id),
    artifact_id uuid not null,
    original_sha256 bytea not null check (octet_length(original_sha256)=32),
    transfer_id uuid not null,
    printer_id uuid not null,
    printer_revision uuid not null,
    bed_revision uuid not null,
    operator_id uuid not null,
    grant_version bigint not null,
    requirements jsonb not null,
    tool smallint not null check (tool between 0 and 3),
    surface text not null check (surface in ('textured_pei','smooth_pei','graphic_effect')),
    reviewed_at timestamptz not null default clock_timestamp(),
    answered_at timestamptz,
    cleared_at timestamptz check (cleared_at is null or answered_at is not null),
    superseded_at timestamptz
);
create unique index production_current_bed_review on production_bed_reviews(job_id)
    where superseded_at is null;
