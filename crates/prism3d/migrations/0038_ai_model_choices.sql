-- Each profile's own choice of model for a feature (ADR 0027): a preferred model and an optional
-- backup. A choice names the provider by kind and address, not by connection, so it outlives the
-- connection being removed and returns when the same provider is connected again. A shipped
-- migration is never edited.

create table ai_model_choices (
    profile_id uuid not null references profiles (id) on delete cascade,
    feature text not null check (feature in ('invoice')),
    role text not null check (role in ('preferred', 'backup')),
    kind text not null check (kind in ('anthropic', 'openai', 'gemini', 'openai_compatible')),
    address text,
    model text not null check (length(model) between 1 and 200),
    updated_at timestamptz not null default now(),
    primary key (profile_id, feature, role),
    constraint ai_model_choices_address check ((kind = 'openai_compatible') = (address is not null))
);
