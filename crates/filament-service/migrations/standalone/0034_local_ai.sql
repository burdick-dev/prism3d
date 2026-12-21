-- Standalone owns its AI settings (ADR 0027). Create Prism3D's final AI schema
-- through 0043, without importing any connections, choices or sign-ins.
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
