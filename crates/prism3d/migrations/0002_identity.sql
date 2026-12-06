-- Identity providers. A shipped migration is never edited; a change is a new file.

create table identity_providers (
    id uuid primary key,
    name text not null check (length(btrim(name)) > 0),
    protocol text not null check (protocol in ('oidc', 'oauth2')),
    enabled boolean not null default true,
    issuer_url text,
    authorize_url text,
    token_url text,
    user_url text,
    scope text,
    response_mode text not null default 'query' check (response_mode in ('query', 'form_post')),
    client_id text not null check (length(client_id) > 0),
    client_secret text not null check (length(client_secret) > 0),
    created_at timestamptz not null default now(),
    constraint identity_providers_oidc check (
        protocol <> 'oidc' or issuer_url is not null
    ),
    constraint identity_providers_oauth2 check (
        protocol <> 'oauth2'
        or (
            authorize_url is not null
            and token_url is not null
            and user_url is not null
        )
    )
);
