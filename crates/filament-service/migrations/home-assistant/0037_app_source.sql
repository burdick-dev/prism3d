-- Only the installation identity persists. The Supervisor supplies the connection.
create table home_assistant_connection (
    singleton boolean primary key default true check (singleton),
    source_id uuid not null default gen_random_uuid(),
    url text not null default 'supervisor' check (url = 'supervisor'),
    revision uuid not null default gen_random_uuid()
);

insert into home_assistant_connection default values;

create view home_assistant_source as
select url, source_id from home_assistant_connection;
