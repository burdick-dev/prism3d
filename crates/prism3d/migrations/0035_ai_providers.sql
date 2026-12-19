-- The AI provider (ADR 0027): one server default, used by every profile without its own, and a
-- profile's own, used for that profile's requests in its place. A key is kept only sealed with the
-- deployment's settings key, never in the clear. A shipped migration is never edited.

create table ai_providers (
    id uuid primary key,
    -- None for the server default.
    profile_id uuid references profiles (id) on delete cascade,
    kind text not null check (kind in ('anthropic', 'openai', 'gemini', 'openai_compatible')),
    model text not null check (length(btrim(model)) between 1 and 200),
    -- Only an OpenAI-compatible provider has an address; the native ones have their own.
    address text,
    -- The host the person confirmed for an address on their network, as host or host:port.
    confirmed_host text,
    sealed_key bytea,
    updated_at timestamptz not null default now(),
    constraint ai_providers_address check ((kind = 'openai_compatible') = (address is not null)),
    constraint ai_providers_native_key check (kind = 'openai_compatible' or sealed_key is not null)
);

create unique index ai_providers_server on ai_providers ((profile_id is null)) where profile_id is null;
create unique index ai_providers_profile on ai_providers (profile_id) where profile_id is not null;
