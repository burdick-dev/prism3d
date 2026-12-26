-- Only the transaction linking a new publication can opt it into a move.
-- Old recordings, failed writes and explicit inline migrations stay put.
alter table timelapse_media add column tier_policy uuid;
alter table timelapse_media add column tier_revision uuid;
alter table timelapse_media add column tier_assignment uuid;
alter table timelapse_media add column finalized_ns bigint check (finalized_ns >= 0);
alter table timelapse_media add column tier_status text;
alter table timelapse_media add column tier_id uuid
    check (tier_id is null or (tier_policy is not null and tier_revision is not null
        and tier_assignment is not null and finalized_ns is not null
        and tier_status is not null and object_id is not null));
create unique index timelapse_tier_ids on timelapse_media(tier_id) where tier_id is not null;
