-- The Tailscale API credential Settings keeps so the Spoolman allowlist can offer tailnet devices
-- by name (ADR 0025). There is at most one. Its secret is never answered back to anyone; the
-- filament service asks Tailscale's API only while it is here.
create table tailscale_connection (
    only_one boolean primary key default true check (only_one),
    -- An API access token, or an OAuth client's secret with its id, exchanged for a token each read.
    client_id text,
    secret text not null check (secret <> ''),
    saved_at timestamptz not null default now(),
    -- What the last read of the tailnet found: its name, such as example-tailnet.ts.net, or why it
    -- failed. Settings shows both.
    tailnet text,
    read_at timestamptz,
    read_failure text,
    -- When the tailnet was last asked, whether or not that worked, so opening Settings again soon
    -- after a failure doesn't ask again.
    tried_at timestamptz
);

-- The tailnet's devices as Tailscale last listed them. A device missing from a later list is kept,
-- marked gone, so the allowlist entries that follow it keep their last addresses.
create table tailnet_devices (
    -- Tailscale's node id.
    id text primary key,
    -- The first label of its MagicDNS name, such as voron.
    name text not null check (char_length(name) between 1 and 80),
    os text not null default '',
    addresses inet[] not null,
    online boolean not null default false,
    last_seen timestamptz,
    gone_since timestamptz
);

-- An allowlist entry added from a device follows it: one entry per address, each naming the device,
-- moved as its addresses change. Forgetting the credential forgets the devices, and their entries
-- stay at their last addresses as ordinary entries.
alter table spoolman_addresses
    add column tailnet_device text references tailnet_devices (id) on delete set null;

create index spoolman_addresses_tailnet_device on spoolman_addresses (tailnet_device)
    where tailnet_device is not null;
