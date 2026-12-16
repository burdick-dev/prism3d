create table discover_settings (
    profile_id uuid primary key,
    provider text,
    credential bytea,
    communities jsonb not null default '[]',
    check ((provider is null) = (credential is null))
);
