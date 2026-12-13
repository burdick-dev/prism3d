-- A spool keeps its own copy of what the catalog says about its filament, color and size (#123,
-- custom spools). `details` is that copy, as JSON with a `schema` number, written by the filament
-- service from the catalog it loaded: the catalog is in memory, not in this database (ADR 0018),
-- so the service fills the copies of the spools already here when it starts, not this migration.
-- While a spool is linked to a catalog color (`catalog_id`), the service keeps the copy in step
-- with each catalog it loads. A spool whose color the catalog lacks keeps its link and its copy,
-- empty or not, until a catalog that has the color fills it.
alter table spools add column details jsonb check (details is null or jsonb_typeof(details) = 'object');

-- The values a person changed on the spool, by field, such as `color.hex`. They win over the copy
-- and are never changed by a catalog update.
alter table spools add column details_edited jsonb not null default '{}'
    check (jsonb_typeof(details_edited) = 'object');

-- A catalog update that changed a spool's copy goes into its history, naming the fields.
alter table spool_events drop constraint spool_events_kind_check;
alter table spool_events add constraint spool_events_kind_check check (
    kind in (
        'added', 'edited', 'weighed', 'holder', 'used_up', 'archived', 'restored', 'moved',
        'tag_added', 'tag_removed', 'details_updated'
    )
);
