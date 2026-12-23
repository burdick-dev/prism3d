-- Keep v1 obligations in the existing reachability graph. Legacy socket
-- references have no proven v1 history or execution parent; leave them as-is.
alter table project_production_references
    add column input_id uuid,
    add column input_request uuid,
    add column input_store uuid,
    add column input_generation uuid,
    add column input_digest bytea,
    add column input_size bigint,
    add constraint protected_loose_input check ((
        case when input_id is null then
            num_nonnulls(input_request, input_store, input_generation, input_digest, input_size) = 0
        else
            artifact_id is not null and plate_number is null
            and input_store is not null and input_generation is not null
            and octet_length(input_digest) = 32 and input_size between 1 and 67108864
            and (input_request is not null or state in ('pending', 'released'))
        end
    ) is true);

-- Request and execution IDs are separate namespaces. Executions cannot be
-- reused under a new parent, even when both parents selected identical bytes.
create unique index project_loose_input_ids
    on project_production_references (input_id, (input_request is not null));
