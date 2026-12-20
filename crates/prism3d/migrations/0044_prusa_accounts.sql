-- Prusa MCP public clients are registered for one exact workshop callback.
create table prusa_clients (
    redirect_uri text primary key,
    client_id text not null
);

-- Only the public client above is shared. Each profile authorizes its own
-- connections, even if two people use the same nickname or Prusa identity.
-- The short check lease serializes refresh-token rotation per connection.
create table prusa_accounts (
    profile_id uuid not null references profiles (id) on delete cascade,
    id uuid not null,
    name text not null check (length(btrim(name)) between 1 and 60),
    subject_hash bytea not null check (octet_length(subject_hash) = 32),
    revision uuid not null,
    sealed_grant bytea,
    checked_at timestamptz not null default now(),
    verified_check uuid,
    check_id uuid,
    check_until timestamptz,
    primary key (profile_id, id),
    unique (profile_id, subject_hash),
    check ((check_id is null) = (check_until is null))
);

create unique index prusa_account_name on prusa_accounts (profile_id, lower(name));

-- Never put a cloud grant or its snapshot in the workshop-wide printer
-- list, event stream, job tracker or inventory. The same physical identity
-- can have independent authorizations and names. A hardware match to a
-- local session takes precedence without changing that session.
alter table printers add column prusa_hardware bytea;

create table prusa_printers (
    profile_id uuid not null,
    account_id uuid not null,
    verified_revision uuid not null,
    id uuid primary key,
    organization_id text not null, -- empty for personal
    provider_id text not null,
    hardware bytea,
    name text not null,
    location text,
    model text,
    online boolean,
    state text,
    checked_at timestamptz not null default now(),
    foreign key (profile_id, account_id) references prusa_accounts (profile_id, id) on delete cascade,
    unique (profile_id, account_id, organization_id, provider_id),
    unique (profile_id, account_id, hardware)
);

-- The latest authorization per profile wins. A disconnect cancels a
-- pending replacement even while its code is being exchanged.
create table prusa_sign_ins (
    profile_id uuid primary key references profiles (id) on delete cascade,
    replacing uuid,
    attempt_hash bytea not null,
    attempt_until timestamptz not null,
    sealed_attempt bytea,
    foreign key (profile_id, replacing) references prusa_accounts (profile_id, id) on delete cascade
);
