-- Never infer the original bytes or a reviewed machine from a legacy claim.
-- Old work remains visible and reconcilable, but cannot be transferred.
alter table production_requests add column original_sha256 bytea
    check (octet_length(original_sha256) = 32);

alter table production_jobs
    add column printer_revision uuid,
    add column printer_model text,
    -- Reserve a fresh opaque destination before the first network write.
    -- Its presence means "possibly sent", not "verified" or "start this".
    add column transfer_id uuid unique,
    -- Matching bytes cannot dismiss a reported start or enqueue.
    add column transfer_alert boolean not null default false;
