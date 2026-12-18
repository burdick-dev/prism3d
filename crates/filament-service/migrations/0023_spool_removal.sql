-- Removing a used-up spool, and deleting a spool by naming a replacement (#123 step 6, ADR 0021).
-- A shipped migration is never edited; a change is a new file.

-- A removed spool leaves every list and picker but keeps its prints and its page. Only a used-up
-- spool can be removed, so a removed one is always archived too.
alter table spools add column removed_at timestamptz;
alter table spools add constraint spools_removed_used_up check (
    removed_at is null or archived_at is not null
);

-- `removed` and `unremoved` go into the spool's history. `took_over` goes into a replacement's,
-- naming the deleted spool whose prints, drying runs and tags it took.
alter table spool_events drop constraint spool_events_kind_check;
alter table spool_events add constraint spool_events_kind_check check (
    kind in (
        'added', 'edited', 'weighed', 'holder', 'used_up', 'archived', 'restored', 'moved',
        'tag_added', 'tag_removed', 'details_updated', 'linked', 'removed', 'unremoved', 'took_over'
    )
);

-- The starting weight of the spool a print was first charged to. A print moved to a replacement
-- keeps working out its grams from it, so a later correction never uses the replacement's own
-- starting weight. Null while the print is on the spool it was first charged to.
alter table spool_prints add column charged_net_grams numeric(12, 3)
    check (charged_net_grams > 0);
