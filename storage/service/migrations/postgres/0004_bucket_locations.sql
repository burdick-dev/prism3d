alter table storage_locations
    add column bucket_binding bytea check (length(bucket_binding) = 32),
    add column bucket_credentials bytea
        check ((bucket_binding is null) = (bucket_credentials is null)),
    add column bucket_ready boolean not null default false
        check (not bucket_ready or bucket_binding is not null),
    add column bucket_charged_bytes bigint not null default 0
        check (bucket_charged_bytes >= 0);

create unique index storage_bucket_bindings on storage_locations (bucket_binding)
    where bucket_binding is not null;
