-- Places (#123 step 5.4): shelves and the boxes inside them, dryers, and the workshop's printers.
-- A shipped migration is never edited; a change is a new file.

-- A box sits inside a shelf or rack, one level deep, so its path reads "Shelf A › Dry box 1".
alter table places add column parent_id uuid references places (id);
alter table places add constraint places_not_own_parent check (parent_id is null or parent_id <> id);

-- How many spools it holds, when that is worth showing. It is shown, not enforced.
alter table places add column capacity integer check (capacity is null or capacity > 0);

-- The order you put places in on the Places page.
alter table places add column position integer not null default 0;

-- A printer place stands for one of the workshop's printers. prism3d owns the printers table, so
-- this is a plain link, not a foreign key: a printer removed there leaves its place here.
alter table places add column printer_id uuid;
create unique index places_printer on places (printer_id) where printer_id is not null;
alter table places add constraint places_printer_kind check (
    printer_id is null or kind = 'printer'
);

-- Where a spool goes back to when it comes out of a printer or a dryer: the last shelf, rack or
-- box it sat in.
alter table spools add column home_place_id uuid references places (id);
update spools s set home_place_id = s.place_id
from places p where p.id = s.place_id and p.kind = 'shelf';

-- Moving a spool goes into its history.
alter table spool_events drop constraint spool_events_kind_check;
alter table spool_events add constraint spool_events_kind_check check (
    kind in ('added', 'edited', 'weighed', 'holder', 'used_up', 'archived', 'restored', 'moved')
);
