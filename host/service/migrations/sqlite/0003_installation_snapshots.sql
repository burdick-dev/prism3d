-- Retain the final tombstone: losing a reply must never authorize a new cut.
create table installation_snapshots (
    id blob primary key check (typeof(id) = 'blob' and length(id) = 16),
    record text not null,
    digest blob not null check (typeof(digest) = 'blob' and length(digest) = 32)
) without rowid;
