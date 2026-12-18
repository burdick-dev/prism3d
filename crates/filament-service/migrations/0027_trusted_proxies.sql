-- The proxies Settings trusts to pass on a caller's address (ADR 0025). The list starts empty, so
-- nothing changes until someone adds one: each API uses the address the bundled proxy saw. An
-- entry is one address or a range, kept with its host bits cleared, and says what is there.
create table trusted_proxies (
    id uuid primary key,
    network cidr not null,
    name text not null check (char_length(name) between 1 and 80),
    created_at timestamptz not null default now(),
    -- When it last passed a caller's address on, so settings can show an entry nothing uses.
    last_forwarded_at timestamptz,
    constraint trusted_proxies_no_overlap exclude using gist (network inet_ops with &&)
);

-- A trusted proxy and a Spoolman allowlist entry never overlap: together they would admit everyone
-- behind the proxy. An exclusion constraint can't span two tables, so a trigger on each checks the
-- other, holding one lock for both so two additions at once can't both pass.
create function trusted_proxies_apart() returns trigger language plpgsql as $$
begin
    perform pg_advisory_xact_lock(hashtext('trusted_proxies and spoolman_addresses'));
    if tg_table_name = 'trusted_proxies' then
        if exists (select 1 from spoolman_addresses a where a.network && new.network) then
            raise exception 'a trusted proxy overlaps a Spoolman allowlist entry'
                using errcode = 'exclusion_violation', constraint = 'trusted_proxies_apart';
        end if;
    elsif exists (select 1 from trusted_proxies p where p.network && new.network) then
        raise exception 'a Spoolman allowlist entry overlaps a trusted proxy'
            using errcode = 'exclusion_violation', constraint = 'spoolman_addresses_apart';
    end if;
    return new;
end
$$;

create trigger trusted_proxies_apart before insert or update of network on trusted_proxies
    for each row execute function trusted_proxies_apart();
create trigger spoolman_addresses_apart before insert or update of network on spoolman_addresses
    for each row execute function trusted_proxies_apart();

-- Where a public API client last called from, as the trusted proxies pass it on, and when.
alter table api_clients add column last_request_at timestamptz, add column last_address inet;
