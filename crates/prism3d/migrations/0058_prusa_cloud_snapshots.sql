-- This permits an explicit request by the owner, never automatic polling.
-- Keep it independent of the optional, admin-configured local Buddy3D feed.
alter table prusa_printers add column cloud_snapshots boolean not null default true;
