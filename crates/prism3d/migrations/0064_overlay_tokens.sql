-- The public id is for revocation. Only a digest of the bearer secret
-- and a fingerprint of the optional video source belong in this table.
create table overlay_tokens (
    id uuid primary key,
    printer_id uuid not null references printers (id) on delete cascade,
    connection_revision uuid not null,
    token_hash bytea not null unique check (octet_length(token_hash) = 32),
    label text not null check (length(btrim(label)) between 1 and 60),
    fields text[] not null,
    video_key bytea check (octet_length(video_key) = 32),
    video_revision uuid,
    created_at timestamptz not null default now(),
    expires_at timestamptz not null,
    revoked boolean not null default false,
    check ((video_key is null) = (video_revision is null)),
    check (cardinality(fields) > 0 or video_key is not null)
);

create index overlay_tokens_printer on overlay_tokens (printer_id);
