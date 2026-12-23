alter table storage_writes
    add column published integer not null default 0
    check (published in (0, 1) and (published = 0 or state = 3));

alter table storage_writes
    add column release_id blob
    check (release_id is null or (published = 1 and length(release_id) = 16));

create unique index storage_release_ids on storage_writes (owner_id, release_id)
    where release_id is not null;
