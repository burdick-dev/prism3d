-- A camera belongs to one private binding, never to a name or hardware match.
alter table prusa_printers
    add column buddy_camera_id uuid unique,
    add column buddy_camera_ip text,
    add check ((buddy_camera_id is null) = (buddy_camera_ip is null)),
    add check (buddy_camera_ip = host(buddy_camera_ip::inet) and (
        buddy_camera_ip::inet <<= inet '10.0.0.0/8' or
        buddy_camera_ip::inet <<= inet '172.16.0.0/12' or
        buddy_camera_ip::inet <<= inet '192.168.0.0/16'
    ));

-- Same-identity reconsent may restore the printer's labels after discovery,
-- but it must never restore a LAN target. Refresh-token rotation is not
-- reconsent and keeps the same revision.
create function forget_prusa_cameras() returns trigger
language plpgsql as $$
begin
    update prusa_printers set buddy_camera_id = null, buddy_camera_ip = null
    where profile_id = old.profile_id and account_id = old.id and buddy_camera_id is not null;
    return null;
end
$$;

create trigger prusa_grant_changed
    after update of revision, sealed_grant on prusa_accounts
    for each row when (old.revision <> new.revision or new.sealed_grant is null)
    execute function forget_prusa_cameras();
