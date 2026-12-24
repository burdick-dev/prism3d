-- Host owns identity, workshop grants, and shared provider configuration.
-- UUIDs are SQLx's 16-byte BLOBs; UTC instants use fixed fractional text.
create table login_attempts (
    state_hash text not null primary key,
    expires_at text not null
);

create table sign_in_policy (
    id integer primary key default 1 check (id = 1),
    required integer not null default 0 check (required in (0, 1))
) without rowid;
insert into sign_in_policy default values;

create table profiles (
    id blob not null primary key,
    name text not null check (length(trim(name)) between 1 and 60),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'),
    workshop_role text not null default 'member' check (workshop_role in ('member', 'admin')),
    -- NULL means all; a JSON array of opaque Machines UUIDs can be empty.
    printer_ids text check (printer_ids is null or json_type(printer_ids) = 'array'),
    suspended integer not null default 0 check (suspended in (0, 1)),
    access_version integer not null default 0,
    check (workshop_role <> 'admin' or printer_ids is null)
);

create table profile_sign_ins (
    issuer text not null,
    subject text not null,
    profile_id blob not null references profiles (id) on delete cascade,
    provider_name text not null,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'),
    link_id blob not null unique,
    primary key (issuer, subject)
);
create index profile_sign_ins_profile on profile_sign_ins (profile_id);

create table passkeys (
    id blob not null primary key,
    profile_id blob not null references profiles (id) on delete cascade,
    credential_id blob not null unique,
    credential text not null check (json_valid(credential)),
    label text not null check (length(trim(label)) between 1 and 60),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'),
    last_used_at text
);
create index passkeys_profile on passkeys (profile_id);

create table workshop_admin_bootstrap (
    singleton integer primary key default 1 check (singleton = 1),
    roster text not null check (json_type(roster) = 'array'),
    nominee blob
) without rowid;
-- A nomination is for the frozen roster only. JSON contains lowercase UUID
-- strings, whereas the foreign profile reference is stored as a UUID BLOB.
create trigger workshop_admin_bootstrap_insert
before insert on workshop_admin_bootstrap
when new.nominee is not null and not exists (
    select 1 from json_each(new.roster) where replace(value, '-', '') = lower(hex(new.nominee))
)
begin
    select raise(abort, 'nominee must be on the frozen roster');
end;
create trigger workshop_admin_bootstrap_update
before update on workshop_admin_bootstrap
when new.nominee is not null and not exists (
    select 1 from json_each(new.roster) where replace(value, '-', '') = lower(hex(new.nominee))
)
begin
    select raise(abort, 'nominee must be on the frozen roster');
end;

create table join_codes (
    id blob not null primary key,
    code_hash text not null unique,
    kind text not null check (kind in ('setup', 'invite', 'device', 'recovery', 'admin_recovery')),
    expires_at text,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'),
    created_by blob references profiles (id) on delete cascade,
    for_profile blob references profiles (id) on delete cascade,
    constraint join_codes_invite_ends check (kind <> 'invite' or expires_at is not null),
    constraint join_codes_for_a_profile check (
        (kind in ('device', 'recovery')) = (for_profile is not null)
        and (kind <> 'device' or expires_at is not null)
        and (kind <> 'recovery' or (created_by is not null and created_by = for_profile))
    ),
    check (kind <> 'admin_recovery' or
        (created_by is null and for_profile is null and expires_at is not null))
);
create unique index one_personal_recovery on join_codes (for_profile) where kind = 'recovery';
create unique index single_admin_recovery on join_codes (kind) where kind = 'admin_recovery';

-- Issuer authority is checked at redemption, not only at invitation time.
create view workshop_joinable_codes as
select id, code_hash from join_codes c where
    (kind = 'setup' and not exists (select 1 from profiles))
    or (expires_at > (strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z') and (
        kind = 'admin_recovery' or (kind = 'invite' and exists (
            select 1 from profiles where id = c.created_by and workshop_role = 'admin' and not suspended
        ))
    ));

create table ai_providers (
    id blob not null primary key,
    kind text not null check (kind in ('anthropic', 'openai', 'gemini', 'xai', 'chatgpt', 'openai_compatible')),
    address text,
    confirmed_host text,
    sealed_key blob,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'),
    updated_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'),
    owner_id blob references profiles (id) on delete cascade,
    constraint ai_providers_address check ((kind = 'openai_compatible') = (address is not null)),
    constraint ai_providers_native_key check (kind = 'openai_compatible' or sealed_key is not null),
    constraint ai_providers_workshop check (
        (owner_id is null)
        = (kind = 'openai_compatible' and confirmed_host is not null and sealed_key is null)
    )
);
-- Non-null owner IDs are BLOBs and addresses TEXT. Opposite storage classes
-- supply collision-free NULL sentinels for PostgreSQL's NULLS NOT DISTINCT.
create unique index ai_providers_once on ai_providers (coalesce(owner_id, ''), kind, coalesce(address, x''));

create table ai_settings_key_check (
    only_row integer primary key default 1 check (only_row = 1),
    sealed blob not null
) without rowid;

create table ai_model_choices (
    profile_id blob not null references profiles (id) on delete cascade,
    feature text not null check (feature in ('invoice')),
    role text not null check (role in ('preferred', 'backup')),
    model text not null check (length(model) between 1 and 200),
    updated_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now') || '000Z'),
    provider_id blob not null references ai_providers (id) on delete cascade,
    primary key (profile_id, feature, role)
);
create index ai_model_choices_provider on ai_model_choices (provider_id);

create table ai_chatgpt_sign_ins (
    state text not null primary key,
    verifier text not null,
    nonce text not null,
    client_id text,
    replaces blob,
    revision text,
    expires_at text not null,
    profile_id blob not null references profiles (id) on delete cascade,
    constraint ai_chatgpt_sign_ins_replaces check ((replaces is null) = (revision is null))
);

create table ai_chatgpt_host (
    only_row integer primary key default 1 check (only_row = 1),
    host_id blob not null,
    client_id text
) without rowid;

-- Only a manually configured source persists a credential. The Supervisor
-- supplies credentials at runtime and reserves its source when mounted.
create table home_assistant_connection (
    singleton integer primary key default 1 check (singleton = 1),
    source_id blob not null,
    url text not null unique,
    access_token text,
    revision blob not null,
    check ((url = 'supervisor') = (access_token is null))
) without rowid;

create view home_assistant_source as
select url, source_id from home_assistant_connection;
