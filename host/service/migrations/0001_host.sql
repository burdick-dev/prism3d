-- Host owns identity, workshop grants, and shared provider configuration.
create table login_attempts (
    state_hash text primary key,
    expires_at timestamptz not null
);

create table sign_in_policy (
    id boolean primary key default true check (id),
    required boolean not null default false
);
insert into sign_in_policy default values;

create table profiles (
    id uuid primary key,
    name text not null check (length(btrim(name)) between 1 and 60),
    created_at timestamptz not null default now(),
    workshop_role text not null default 'member' check (workshop_role in ('member', 'admin')),
    -- An opaque list of Machines IDs. NULL means all, an empty list means none.
    printer_ids uuid[],
    suspended boolean not null default false,
    access_version bigint not null default 0,
    check (workshop_role <> 'admin' or printer_ids is null)
);

create table profile_sign_ins (
    issuer text not null,
    subject text not null,
    profile_id uuid not null references profiles (id) on delete cascade,
    provider_name text not null,
    created_at timestamptz not null default now(),
    link_id uuid not null default gen_random_uuid() unique,
    primary key (issuer, subject)
);
create index profile_sign_ins_profile on profile_sign_ins (profile_id);

create table passkeys (
    id uuid primary key,
    profile_id uuid not null references profiles (id) on delete cascade,
    credential_id bytea not null unique,
    credential jsonb not null,
    label text not null check (length(btrim(label)) between 1 and 60),
    created_at timestamptz not null default now(),
    last_used_at timestamptz
);
create index passkeys_profile on passkeys (profile_id);

create table workshop_admin_bootstrap (
    singleton boolean primary key default true check (singleton),
    roster uuid[] not null,
    nominee uuid,
    check (nominee is null or nominee = any(roster))
);

create table join_codes (
    id uuid primary key,
    code_hash text not null unique,
    kind text not null check (kind in ('setup', 'invite', 'device', 'recovery', 'admin_recovery')),
    expires_at timestamptz,
    created_at timestamptz not null default now(),
    created_by uuid references profiles (id) on delete cascade,
    for_profile uuid references profiles (id) on delete cascade,
    constraint join_codes_invite_ends check (kind <> 'invite' or expires_at is not null),
    constraint join_codes_for_a_profile check (
        (kind in ('device', 'recovery')) = (for_profile is not null)
        and (kind <> 'device' or expires_at is not null)
        and (kind <> 'recovery' or (created_by is not null and created_by = for_profile))
    ),
    check (kind <> 'admin_recovery' or
        (created_by is null and for_profile is null and expires_at is not null))
);
create unique index one_personal_recovery on join_codes (for_profile) where kind = 'recovery';
create unique index single_admin_recovery on join_codes (kind) where kind = 'admin_recovery';

-- Issuer authority is checked at redemption, not only at invitation time.
create view workshop_joinable_codes as
select id, code_hash from join_codes c where
    (kind = 'setup' and not exists (select from profiles))
    or (expires_at > clock_timestamp() and (
        kind = 'admin_recovery' or (kind = 'invite' and exists (
            select from profiles where id = c.created_by and workshop_role = 'admin' and not suspended
        ))
    ));

create table ai_providers (
    id uuid primary key,
    kind text not null check (kind in ('anthropic', 'openai', 'gemini', 'xai', 'chatgpt', 'openai_compatible')),
    address text,
    confirmed_host text,
    sealed_key bytea,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    owner_id uuid references profiles (id) on delete cascade,
    constraint ai_providers_address check ((kind = 'openai_compatible') = (address is not null)),
    constraint ai_providers_native_key check (kind = 'openai_compatible' or sealed_key is not null),
    -- Only a confirmed, credential-free local service is shared.
    constraint ai_providers_workshop check (
        (owner_id is null)
        = (kind = 'openai_compatible' and confirmed_host is not null and sealed_key is null)
    )
);
create unique index ai_providers_once on ai_providers (owner_id, kind, address) nulls not distinct;

create table ai_settings_key_check (
    only_row boolean primary key default true check (only_row),
    sealed bytea not null
);

create table ai_model_choices (
    profile_id uuid not null references profiles (id) on delete cascade,
    feature text not null check (feature in ('invoice')),
    role text not null check (role in ('preferred', 'backup')),
    model text not null check (length(model) between 1 and 200),
    updated_at timestamptz not null default now(),
    provider_id uuid not null references ai_providers (id) on delete cascade,
    primary key (profile_id, feature, role)
);
create index ai_model_choices_provider on ai_model_choices (provider_id);

create table ai_chatgpt_sign_ins (
    state text primary key,
    verifier text not null,
    nonce text not null,
    client_id text,
    replaces uuid,
    revision timestamptz,
    expires_at timestamptz not null,
    profile_id uuid not null references profiles (id) on delete cascade,
    constraint ai_chatgpt_sign_ins_replaces check ((replaces is null) = (revision is null))
);

create table ai_chatgpt_host (
    only_row boolean primary key default true check (only_row),
    host_id uuid not null,
    client_id text
);

-- Only a manually configured source persists a credential. The Supervisor
-- supplies credentials at runtime and reserves its source when mounted.
create table home_assistant_connection (
    singleton boolean primary key default true check (singleton),
    source_id uuid not null default gen_random_uuid(),
    url text not null unique,
    access_token text,
    revision uuid not null default gen_random_uuid(),
    check ((url = 'supervisor') = (access_token is null))
);

create view home_assistant_source as
select url, source_id from home_assistant_connection;
