alter table storage_writes
    add column published boolean not null default false
    check (not published or state = 3);

alter table storage_writes
    add column release_id uuid check (release_id is null or published);

create unique index storage_release_ids on storage_writes (owner_id, release_id)
    where release_id is not null;
