-- Numbers for the Spoolman-compatible API's vendors and filaments (ADR 0014). Spoolman's clients
-- convert every id to an integer; a spool's is its own number, and these give the others theirs.
-- A number is never given to another vendor or filament, so a client that kept one never finds a
-- different one under it.

-- A vendor is a brand, as the spools' own values name it, with case ignored.
create table spoolman_vendors (
    number bigint generated always as identity primary key,
    brand text not null,
    created_at timestamptz not null default now()
);
create unique index spoolman_vendors_brand on spoolman_vendors (lower(brand));

-- A filament is a catalog color, or none for a custom spool, with every value it shows: spools
-- whose values all match share one, and a spool with a value of its own gets its own.
create table spoolman_filaments (
    number bigint generated always as identity primary key,
    key jsonb not null unique,
    created_at timestamptz not null default now()
);
