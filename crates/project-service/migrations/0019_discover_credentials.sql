-- Each connection belongs to one profile. The existing envelope already binds
-- the ciphertext to both IDs, so an upgrade does not need the encryption key.
create table discover_credentials (
    profile_id uuid not null,
    provider text not null check (provider in ('brave', 'tavily', 'serper')),
    credential bytea,
    provider_revision bigint not null default 0,
    last_check_attempt bigint,
    checked_at timestamptz,
    connection_error text,
    check (credential is not null or checked_at is null),
    check (checked_at is not null or (last_check_attempt is null and connection_error is null)),
    primary key (profile_id, provider)
);

-- Do not migrate retired providers or invent a check time for old keys.
insert into discover_credentials (profile_id, provider, credential, provider_revision,
                                  last_check_attempt, checked_at, connection_error)
select profile_id, provider, credential, provider_revision, last_check_attempt, checked_at, connection_error
from discover_settings where provider = 'brave';

alter table discover_settings drop column provider, drop column credential,
    drop column provider_revision, drop column last_check_attempt,
    drop column checked_at, drop column connection_error;
