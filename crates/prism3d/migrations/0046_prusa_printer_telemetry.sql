-- Only the latest verified, allowlisted readings for this private binding.
-- Older snapshots have no readings until the owner explicitly refreshes.
alter table prusa_printers add column telemetry jsonb;
