create table project_storage_settings (
    singleton boolean primary key default true check (singleton),
    revision uuid not null,
    endpoint text,
    bucket text,
    region text,
    credentials bytea,
    -- A digest of the store (mode plus destination), not of its credentials.
    bound_destination bytea check (octet_length(bound_destination) = 32),
    check (
        (bucket is null and endpoint is null and region is null and credentials is null)
        or (bucket is not null and region is not null and credentials is not null)
    )
);

insert into project_storage_settings (revision) values (gen_random_uuid());
