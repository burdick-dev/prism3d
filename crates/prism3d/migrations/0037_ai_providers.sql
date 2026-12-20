-- The server's connected AI providers (ADR 0027), which every profile uses. A provider is the
-- connection only: each profile chooses, for each feature, a model from those the providers list. A key is kept only sealed with the
-- deployment's settings key, never in the clear. A shipped migration is never edited.

create table ai_providers (
    id uuid primary key,
    kind text not null check (kind in ('anthropic', 'openai', 'gemini', 'openai_compatible')),
    -- Only an OpenAI-compatible provider has an address; the native ones have their own.
    address text,
    -- The host the person confirmed for an address on their network, as the address names it: with
    -- its port when it has one.
    confirmed_host text,
    sealed_key bytea,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    constraint ai_providers_address check ((kind = 'openai_compatible') = (address is not null)),
    constraint ai_providers_native_key check (kind = 'openai_compatible' or sealed_key is not null)
);

-- One connection to a provider at one address.
create unique index ai_providers_once on ai_providers (kind, address) nulls not distinct;

-- A value only the deployment's settings key opens. At start, a key that does not open it while
-- keys are saved is not the one they were sealed with, and no new key is sealed with it.
create table ai_settings_key_check (
    only_row boolean primary key default true check (only_row),
    sealed bytea not null
);
