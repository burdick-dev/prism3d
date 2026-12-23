alter table storage_writes
    add column disposition smallint not null default 0
    check (disposition between 0 and 2 and (disposition <> 1 or state = 3));

alter table storage_writes
    add column release_id uuid check (release_id is null or disposition = 1);

create unique index storage_release_ids on storage_writes (owner_id, release_id)
    where release_id is not null;
