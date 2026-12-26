-- No row means the workshop has not opted in to release checks.
create table release_updates (
    singleton boolean primary key default true check (singleton),
    revision uuid not null,
    result text
);
