-- One connection, owned by the printer service. Only the server uses the token.
create table home_assistant_connection (
    singleton boolean primary key default true check (singleton),
    source_id uuid not null default gen_random_uuid(),
    url text not null unique,
    access_token text not null,
    revision uuid not null default gen_random_uuid()
);
