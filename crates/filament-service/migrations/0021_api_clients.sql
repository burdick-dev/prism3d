-- The public filament API's clients and the access tokens issued to them (ADR 0021). A client
-- belongs to the workshop, so it names no profile. Its secret and its tokens are kept only as
-- SHA-256 hashes: each is 32 random bytes, so a hash cannot be reversed by guessing.
create table api_clients (
    id uuid primary key,
    name text not null,
    scopes text[] not null,
    secret_hash bytea not null,
    created_at timestamptz not null default now(),
    -- When it last got a token, so settings can show a client nothing uses any more.
    last_token_at timestamptz,
    -- A revoked client keeps its row: the print and report ids it sent stay scoped to it.
    revoked_at timestamptz
);

create table api_tokens (
    token_hash bytea primary key,
    client_id uuid not null references api_clients (id),
    scopes text[] not null,
    expires_at timestamptz not null
);

create index api_tokens_expires_at on api_tokens (expires_at);

-- Two clients in use never share a name, so settings can tell them apart.
create unique index api_clients_name_in_use on api_clients (lower(name)) where revoked_at is null;
