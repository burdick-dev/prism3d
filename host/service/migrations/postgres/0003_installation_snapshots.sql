-- Retain the final tombstone: losing a reply must never authorize a new cut.
create table installation_snapshots (
    id uuid primary key,
    record text not null,
    digest bytea not null check (octet_length(digest) = 32)
);
