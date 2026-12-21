-- Standalone Filament owns its local identities (ADR 0022). The bundle uses
-- Prism3D's records instead. Never adopt profiles or seed an administrator.
create table login_attempts (
    state_hash text primary key,
    expires_at timestamptz not null
);

create table sign_in_policy (
    id boolean primary key default true check (id),
    required boolean not null default false
);
insert into sign_in_policy (required) values (false);

create table profiles (
    id uuid primary key,
    name text not null check (length(btrim(name)) between 1 and 60),
    created_at timestamptz not null default now(),
    workshop_role text not null default 'member' check (workshop_role in ('member', 'admin')),
    -- Part of the shared grant format, not a reference to a printer table.
    printer_ids uuid[],
    suspended boolean not null default false,
    access_version bigint not null default 0,
    check (workshop_role <> 'admin' or printer_ids is null)
);

create table profile_sign_ins (
    issuer text not null,
    subject text not null,
    profile_id uuid not null references profiles (id) on delete cascade,
    provider_name text not null,
    created_at timestamptz not null default now(),
    link_id uuid not null default gen_random_uuid() unique,
    primary key (issuer, subject)
);
create index profile_sign_ins_profile on profile_sign_ins (profile_id);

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

-- The shared login checks for a pending upgrade nomination. A fresh identity
-- store has no legacy roster, even when its inventory already contains spools.
create table workshop_admin_bootstrap (
    singleton boolean primary key default true check (singleton),
    roster uuid[] not null,
    nominee uuid,
    check (nominee is null or nominee = any(roster))
);

create table join_codes (
    id uuid primary key,
    code_hash text not null unique,
    kind text not null check (kind in ('setup', 'invite', 'device', 'recovery', 'admin_recovery')),
    expires_at timestamptz,
    created_at timestamptz not null default now(),
    created_by uuid references profiles (id) on delete cascade,
    for_profile uuid references profiles (id) on delete cascade,
    constraint join_codes_invite_ends check (kind <> 'invite' or expires_at is not null),
    constraint join_codes_for_a_profile check (
        (kind in ('device','recovery')) = (for_profile is not null)
        and (kind <> 'device' or expires_at is not null)
        and (kind <> 'recovery' or (created_by is not null and created_by = for_profile))
    ),
    check (kind <> 'admin_recovery' or
        (created_by is null and for_profile is null and expires_at is not null))
);
create unique index one_personal_recovery on join_codes (for_profile) where kind='recovery';
create unique index single_admin_recovery on join_codes (kind) where kind='admin_recovery';

-- Issuer authority is checked at redemption, not only at invitation time.
create view workshop_joinable_codes as
select id, code_hash from join_codes c where
    (kind = 'setup' and not exists(select from profiles))
    or (expires_at > clock_timestamp() and (
        kind = 'admin_recovery' or (kind = 'invite' and exists(
            select from profiles where id=c.created_by and workshop_role='admin' and not suspended
        ))
    ));
