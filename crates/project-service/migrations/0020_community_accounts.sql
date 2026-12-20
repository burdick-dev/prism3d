-- A pending browser consent does not replace the current grant until verified.
-- No authorization codes, refresh tokens, profile metadata or model data.
create table community_accounts (
    profile_id uuid not null,
    service text not null check (service = 'myminifactory'),
    revision uuid,
    credential bytea,
    expires_at bigint,
    checked_at timestamptz,
    pending_hash bytea,
    pending_until timestamptz,
    claimed boolean not null default false,
    primary key (profile_id, service),
    check ((pending_hash is null) = (pending_until is null)),
    check ((revision is null) = (checked_at is null)),
    check ((credential is null) = (expires_at is null)),
    check (credential is null or revision is not null)
);
