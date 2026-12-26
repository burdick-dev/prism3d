-- No row means the workshop has not opted in to release checks.
create table release_updates (
    singleton integer primary key default 1 check (singleton = 1),
    revision blob not null check (typeof(revision) = 'blob' and length(revision) = 16),
    result text
) without rowid;
