-- Linking a custom spool to a catalog color (#123) goes into its history: the color it was linked
-- to, the catalog version its new copy came from, and the values it kept as its own.
alter table spool_events drop constraint spool_events_kind_check;
alter table spool_events add constraint spool_events_kind_check check (
    kind in (
        'added', 'edited', 'weighed', 'holder', 'used_up', 'archived', 'restored', 'moved',
        'tag_added', 'tag_removed', 'details_updated', 'linked'
    )
);
