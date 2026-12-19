-- Spools on order (ADR 0026): bought but not yet arrived. Such a spool has no place, home, spot or
-- position, is never archived, and counts in no stock, AMS matching, usage or drying until it is
-- received, which gives it a place and clears this.
alter table spools add column on_order boolean not null default false;
alter table spools add constraint spools_on_order_unplaced check (
    not on_order or (
        place_id is null and home_place_id is null and spot_column is null and spot_row is null
        and home_column is null and home_row is null and position is null and archived_at is null
    )
);
create index spools_on_order on spools (number) where on_order;

alter table spool_events drop constraint spool_events_kind_check;
alter table spool_events add constraint spool_events_kind_check check (
    kind in (
        'added', 'edited', 'weighed', 'holder', 'used_up', 'archived', 'restored', 'moved',
        'tag_added', 'tag_removed', 'details_updated', 'linked', 'removed', 'unremoved', 'took_over',
        'usage_reported', 'received'
    )
);
