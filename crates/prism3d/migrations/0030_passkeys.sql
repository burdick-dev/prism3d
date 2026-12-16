-- Passkeys (ADR 0004). A profile holds one or more. Only what checking a passkey needs is kept:
-- its credential id, the public key and counter the passkey library keeps with it, and a label
-- its person chose. Nothing about the device or the person.
create table passkeys (
    id uuid primary key,
    profile_id uuid not null references profiles (id) on delete cascade,
    credential_id bytea not null unique,
    credential jsonb not null,
    label text not null check (length(btrim(label)) between 1 and 60),
    created_at timestamptz not null default now(),
    last_used_at timestamptz
);

create index passkeys_profile on passkeys (profile_id);

-- Removing a profile withdraws the invite codes it made.
alter table join_codes add column created_by uuid references profiles (id) on delete cascade;
