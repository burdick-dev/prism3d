alter table storage_locations
    add column bucket_binding blob check (length(bucket_binding) = 32);

alter table storage_locations
    add column bucket_credentials blob
        check ((bucket_binding is null) = (bucket_credentials is null));

alter table storage_locations
    add column bucket_ready integer not null default 0
        check (bucket_ready in (0, 1) and (bucket_ready = 0 or bucket_binding is not null));

alter table storage_locations
    add column bucket_charged_bytes integer not null default 0
        check (bucket_charged_bytes >= 0);

create unique index storage_bucket_bindings on storage_locations (bucket_binding)
    where bucket_binding is not null;
