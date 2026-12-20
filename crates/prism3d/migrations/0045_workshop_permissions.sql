-- A guest has no profile. NULL printer_ids means all local printers;
-- an explicit empty array means none. Roles never grant project membership.
alter table profiles
    add column workshop_role text not null default 'member'
        check (workshop_role in ('member', 'admin')),
    add column printer_ids uuid[],
    add column suspended boolean not null default false,
    add column access_version bigint not null default 0,
    add check (workshop_role <> 'admin' or printer_ids is null);

-- New provider sessions name the precise link, not just a configured provider.
alter table profile_sign_ins add column link_id uuid not null default gen_random_uuid() unique;

-- Only installations with existing profiles need a nomination. Never
-- elect the first visitor, or elect again if the roster later shrinks.
create table workshop_admin_bootstrap (
    singleton boolean primary key default true check (singleton),
    roster uuid[] not null,
    nominee uuid,
    check (nominee is null or nominee = any(roster))
);
insert into workshop_admin_bootstrap (roster, nominee)
select ids, case when cardinality(ids)=1 then ids[1] end
from (select array_agg(id order by id) as ids from profiles) existing
where ids is not null;

-- An outstanding recovery ceremony must not enroll a key on a future Admin.
delete from join_codes where kind in ('device','recovery','invite');
alter table join_codes
    drop constraint join_codes_for_a_profile,
    add constraint join_codes_for_a_profile check (
        (kind in ('device','recovery')) = (for_profile is not null)
        and (kind <> 'device' or expires_at is not null)
        and (kind <> 'recovery' or (created_by is not null and created_by = for_profile)));
create unique index one_personal_recovery on join_codes (for_profile) where kind='recovery';

-- A deployment recovery code creates a new profile. It must never work
-- as a passkey enrollment for a profile that already exists.
alter table join_codes
    drop constraint join_codes_kind_check,
    add constraint join_codes_kind_check
        check (kind in ('setup','invite','device','recovery','admin_recovery')),
    add check (kind <> 'admin_recovery' or
        (created_by is null and for_profile is null and expires_at is not null));
create unique index single_admin_recovery on join_codes (kind) where kind='admin_recovery';

-- Both presentation and final consumption check the issuer. Revoking grants
-- also deletes outstanding codes in the same transaction as the change.
create view workshop_joinable_codes as
select id, code_hash from join_codes c where
    (kind = 'setup' and not exists(select from profiles))
    or (expires_at > clock_timestamp() and (
        kind = 'admin_recovery' or (kind = 'invite' and exists(
            select from profiles where id=c.created_by and workshop_role='admin' and not suspended
        ))
    ));
