-- Standalone Filament owns the connection (Prism3D migrations 0021 and 0023).
create table home_assistant_connection (
    singleton boolean primary key default true check (singleton),
    source_id uuid not null default gen_random_uuid(),
    url text not null unique,
    access_token text not null,
    revision uuid not null default gen_random_uuid()
);

create view home_assistant_source as
select url, source_id from home_assistant_connection;
