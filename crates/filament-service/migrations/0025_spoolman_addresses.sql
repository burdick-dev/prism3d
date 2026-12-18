-- The addresses allowed to reach the Spoolman-compatible API (ADR 0014). The list starts empty,
-- so nothing reaches /spoolman until someone adds an address in settings. An entry is one address
-- or a range, kept with its host bits cleared, and says what is there.
create table spoolman_addresses (
    id uuid primary key,
    network cidr not null,
    name text not null check (char_length(name) between 1 and 80),
    created_at timestamptz not null default now(),
    -- When a request last came from it, so settings can show an entry nothing uses.
    last_request_at timestamptz,
    -- Entries never overlap, so each caller matches at most one of them.
    constraint spoolman_addresses_no_overlap exclude using gist (network inet_ops with &&)
);
