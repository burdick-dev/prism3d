-- One connection, owned by the printer service. Only the server uses the token.
create table home_assistant_connection (
    singleton boolean primary key default true check (singleton),
    url text not null unique,
    access_token text not null
);
