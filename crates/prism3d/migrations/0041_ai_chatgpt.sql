-- ChatGPT joins the AI providers (ADR 0027): connected once, by signing in with ChatGPT rather than
-- with a key. Its sealed sign-in is kept where a native provider keeps its sealed key.
alter table ai_providers
    drop constraint ai_providers_kind_check,
    add constraint ai_providers_kind_check
        check (kind in ('anthropic', 'openai', 'gemini', 'xai', 'chatgpt', 'openai_compatible'));

alter table ai_model_choices
    drop constraint ai_model_choices_kind_check,
    add constraint ai_model_choices_kind_check
        check (kind in ('anthropic', 'openai', 'gemini', 'xai', 'chatgpt', 'openai_compatible'));

-- A sign-in started and not yet finished. It is used once, then removed; one left unfinished
-- expires. The verifier proves the finish comes from the server that started it.
create table ai_chatgpt_sign_ins (
    state text primary key,
    verifier text not null,
    nonce text not null,
    -- The client id this server was issued, or null while it has none yet.
    client_id text,
    -- The ChatGPT connection a sign-in again replaces, as the person saw it; null to connect ChatGPT
    -- where none is. Finishing saves only while that is still so.
    replaces uuid,
    revision timestamptz,
    expires_at timestamptz not null,
    constraint ai_chatgpt_sign_ins_replaces check ((replaces is null) = (revision is null))
);

-- This server as OpenAI knows it: the host id it names in every sign-in, and the client id OpenAI
-- issued at its first sign-in.
create table ai_chatgpt_host (
    only_row boolean primary key default true check (only_row),
    host_id uuid not null,
    client_id text
);
