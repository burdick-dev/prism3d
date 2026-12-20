-- Each connection belongs to one profile. The existing envelope already binds
-- the ciphertext to both IDs, so an upgrade does not need the encryption key.
create table discover_credentials (
    profile_id uuid not null,
    provider text not null check (provider in ('brave', 'tavily', 'serper')),
    credential bytea not null,
    checked_at timestamptz,
    primary key (profile_id, provider)
);

-- Do not migrate retired providers or invent a check time for old keys.
insert into discover_credentials (profile_id, provider, credential)
select profile_id, provider, credential from discover_settings where provider = 'brave';

alter table discover_settings drop column provider, drop column credential;
