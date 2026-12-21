-- Never infer the original bytes or a reviewed machine from a legacy claim.
-- Old work remains visible and reconcilable, but cannot be transferred.
alter table production_requests add column original_sha256 bytea
    check (octet_length(original_sha256) = 32);

-- Once the destination is reserved, a missing receipt means reconciliation
-- is required. A crash or failed commit cannot promote it to a safe upload.
create type production_transfer_receipt as enum ('verified', 'unexpected_print');
alter table production_jobs
    add column printer_revision uuid,
    add column printer_model text,
    -- Reserve a fresh opaque destination before the first network write.
    -- Its presence means "possibly sent", not "verified" or "start this".
    add column transfer_id uuid unique,
    add column transfer_receipt production_transfer_receipt,
    add check (transfer_receipt is null or transfer_id is not null);
