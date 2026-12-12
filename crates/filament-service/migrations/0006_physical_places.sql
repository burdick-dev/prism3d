-- Places as they physically are (ADR 0019, #12). A shipped migration is never edited; a change is
-- a new file.

-- A cabinet joins shelves and dryers. Printer places stay until AMS units and external holders
-- take their spools.
alter table places drop constraint places_kind_check;
alter table places add constraint places_kind_check check (
    kind in ('shelf', 'cabinet', 'dryer', 'printer', 'used')
);

-- A shelf or cabinet is columns side by side, like bookcases in a library, each with rows. Other
-- places have neither.
alter table places add column column_count integer check (column_count > 0);
alter table places add column row_count integer check (row_count > 0);
update places set column_count = 1, row_count = 1 where kind = 'shelf';
alter table places add constraint places_grid check (
    (kind in ('shelf', 'cabinet')) = (column_count is not null and row_count is not null)
);

-- Whether a cabinet has an active dehumidifier.
alter table places add column dehumidifier boolean not null default false;
alter table places add constraint places_dehumidifier check (not dehumidifier or kind = 'cabinet');

-- Places do not nest: a box becomes a place of its own and keeps its spools. Capacity gives way
-- to columns and rows.
alter table places drop column parent_id;
alter table places drop column capacity;

-- A spool's spot on a shelf or cabinet: a column and a row, or neither when no one has said yet.
-- Its home keeps a spot the same way.
alter table spools add column spot_column integer check (spot_column > 0);
alter table spools add column spot_row integer check (spot_row > 0);
alter table spools add constraint spools_spot check ((spot_column is null) = (spot_row is null));
alter table spools add column home_column integer check (home_column > 0);
alter table spools add column home_row integer check (home_row > 0);
alter table spools add constraint spools_home_spot check ((home_column is null) = (home_row is null));

-- A place and a spot as a person reads them: "Cube shelf, column 3, row 1", or "Bookshelf, row 2"
-- when the place has one column.
create function spot_text(name text, column_count integer, spot_column integer, spot_row integer)
returns text language sql immutable as $$
    select case
        when spot_row is null then name
        when coalesce(column_count, 1) > 1 then
            name || ', column ' || spot_column || ', row ' || spot_row
        else name || ', row ' || spot_row
    end
$$;
