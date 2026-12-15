-- People are local profiles (ADR 0004). A profile holds a name its person chose and nothing a
-- provider said about them: no email address, real name or picture. A provider identity is linked
-- to one profile by the provider's issuer and its subject, the opaque account id it gives.
-- A shipped migration is never edited; a change is a new file.

create table profiles (
    id uuid primary key,
    name text not null check (length(btrim(name)) between 1 and 60),
    created_at timestamptz not null default now()
);

create table profile_sign_ins (
    issuer text not null,
    subject text not null,
    profile_id uuid not null references profiles (id) on delete cascade,
    -- The provider's name when it was linked, as settings shows it.
    provider_name text not null,
    created_at timestamptz not null default now(),
    primary key (issuer, subject)
);

create index profile_sign_ins_profile on profile_sign_ins (profile_id);

-- One-time codes that make a profile. A setup code is printed in the log at start while no
-- profile exists, and works only then. An invite code is made by someone signed in and works until
-- it ends or is withdrawn. Only a hash of each is kept; a code is gone once used.
create table join_codes (
    id uuid primary key,
    code_hash text not null unique,
    kind text not null check (kind in ('setup', 'invite')),
    expires_at timestamptz,
    created_at timestamptz not null default now(),
    constraint join_codes_invite_ends check (kind <> 'invite' or expires_at is not null)
);
