-- Only the transaction linking a new publication can opt it into a move.
-- Old recordings, failed writes and explicit inline migrations stay put.
alter table timelapse_media add column tier_policy blob check (length(tier_policy) = 16);
alter table timelapse_media add column tier_revision blob check (length(tier_revision) = 16);
alter table timelapse_media add column tier_assignment blob check (length(tier_assignment) = 16);
alter table timelapse_media add column finalized_ns integer check (finalized_ns >= 0);
alter table timelapse_media add column tier_status text;
alter table timelapse_media add column tier_id blob
    check (tier_id is null or (length(tier_id) = 16 and tier_policy is not null
        and tier_revision is not null and tier_assignment is not null
        and finalized_ns is not null and tier_status is not null and object_id is not null));
create unique index timelapse_tier_ids on timelapse_media(tier_id) where tier_id is not null;
