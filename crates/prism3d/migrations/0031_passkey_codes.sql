-- Codes that add a passkey to a profile that exists (ADR 0004). A signed-in person makes an
-- "Add a device" code for their own profile, which ends after ten minutes, or a recovery code for
-- someone else's, which ends after a day. Either works once. Removing the profile it is for
-- withdraws it, as removing the profile that made it does.

alter table join_codes drop constraint join_codes_kind_check;
alter table join_codes
    add constraint join_codes_kind_check check (kind in ('setup', 'invite', 'device', 'recovery'));

alter table join_codes add column for_profile uuid references profiles (id) on delete cascade;

alter table join_codes
    add constraint join_codes_for_a_profile check (
        (kind in ('device', 'recovery')) = (for_profile is not null)
        and (kind not in ('device', 'recovery') or expires_at is not null)
    );
