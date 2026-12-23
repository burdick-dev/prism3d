-- An intent precedes any dependent queue work. In particular it is not a
-- plate_request, and neither the intent nor a missing reply releases a hold.
-- This journal enrolls only loose G-code; plate and format are fixed by shape.
create table request_input_preparations (
    request_id uuid primary key,
    submitter uuid not null,
    artifact_id uuid not null,
    projects_store uuid not null,
    projects_generation uuid not null,
    original_id uuid not null,
    original_digest bytea not null check (octet_length(original_digest) = 32),
    original_size bigint not null check (original_size > 0)
);
