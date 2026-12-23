create sequence discover_check_attempt;

alter table discover_settings
    add column provider_revision bigint not null default 0,
    add column last_check_attempt bigint,
    add column checked_at timestamptz,
    add column connection_error text,
    add check (provider is not null or checked_at is null),
    add check (checked_at is not null or (last_check_attempt is null and connection_error is null));
