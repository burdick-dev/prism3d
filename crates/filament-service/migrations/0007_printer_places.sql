-- AMS units and external holders as places (ADR 0019, #12). A printer itself is no longer a place:
-- each printer place becomes that printer's external holder, and its spools stay in it. A shipped
-- migration is never edited; a change is a new file.

alter table places drop constraint places_kind_check;
alter table places drop constraint places_printer_kind;
drop index places_printer;

-- An external holder is part of its printer, keyed as the printer service keys it (`external`, or
-- `external:255` on an H2), with the name the printer gives it, such as "External left". Its place
-- is named after its printer and that label.
alter table places add column holder text;
alter table places add column label text;

-- An AMS is its own place, attached to `printer_id` now or last. It is recognized by its serial
-- number when the printer reports one, else by its printer and the printer's id for it.
alter table places add column unit_id integer;
alter table places add column unit_serial text;
alter table places add column unit_model text;
alter table places add column position_count integer check (position_count > 0);

update places set kind = 'external', holder = 'external', label = 'External' where kind = 'printer';

alter table places add constraint places_kind_check check (
    kind in ('shelf', 'cabinet', 'dryer', 'ams', 'external', 'used')
);
alter table places add constraint places_printer_kind check (
    (kind in ('ams', 'external')) = (printer_id is not null)
);
alter table places add constraint places_external check (
    (kind = 'external') = (holder is not null and label is not null)
);
alter table places add constraint places_ams check (
    (kind = 'ams') = (position_count is not null)
    and (kind = 'ams' or (unit_id is null and unit_serial is null and unit_model is null))
);
create unique index places_external_holder on places (printer_id, holder) where kind = 'external';
create unique index places_ams_serial on places (unit_serial)
    where kind = 'ams' and unit_serial is not null;
create unique index places_ams_unit on places (printer_id, unit_id)
    where kind = 'ams' and unit_serial is null;

-- A spool's position in an AMS, or none when no one has said yet. Only an AMS has positions, so a
-- spool never has both a position and a column and row.
alter table spools add column position integer check (position > 0);
alter table spools add constraint spools_position check (position is null or spot_row is null);

-- A place as a person reads it: an external holder by its printer and label ("H2D External
-- left"), any other place by its own name. `printer_name` is null once the printer is removed.
create function place_name(name text, label text, printer_name text)
returns text language sql immutable as $$
    select coalesce(printer_name || ' ' || label, name)
$$;

-- A place and a spot or position as a person reads them: "H2D A, position 3", or as `spot_text`
-- reads a shelf or cabinet.
create function spot_text(
    name text, column_count integer, spot_column integer, spot_row integer, ams_position integer
)
returns text language sql immutable as $$
    select case
        when ams_position is not null then name || ', position ' || ams_position
        else spot_text(name, column_count, spot_column, spot_row)
    end
$$;
