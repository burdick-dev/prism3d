-- An AMS first reported without a serial number and later with one got a second place (ADR 0019):
-- the serial matched no place, so one was added, and the first kept what was recorded against it.
-- The service now gives the first place the serial instead. This merges each pair already here
-- into the first place, as the service would have: it keeps its id, name and order, takes the
-- serial, model and positions of the second, and everything that named the second names it.
--
-- A pair is an AMS place without a serial and the one AMS place with a serial on the same printer
-- and unit id, added after it. A port that had more than one AMS with a serial is left alone.

create temporary table ams_place_pairs on commit drop as
select first.id as kept, second.id as merged, second.unit_serial, second.unit_model,
       second.position_count
from places first
join places second on second.kind = 'ams' and second.unit_serial is not null
    and second.printer_id = first.printer_id and second.unit_id = first.unit_id
    and second.created_at > first.created_at
where first.kind = 'ams' and first.unit_serial is null
    and (select count(*) from places other where other.kind = 'ams'
         and other.unit_serial is not null and other.printer_id = first.printer_id
         and other.unit_id = first.unit_id) = 1;

-- A position both places hold a spool in keeps the one placed last, the second place's on a tie,
-- and the other becomes not placed. The printer's current report is applied afterwards, and it
-- moves a spool only when that spool was placed before the printer saw the position.
update spools s set place_id = null, position = null
from ams_place_pairs pair
where s.place_id in (pair.kept, pair.merged) and s.archived_at is null and s.position is not null
    and exists (select 1 from spools later
                where later.place_id in (pair.kept, pair.merged) and later.place_id <> s.place_id
                and later.archived_at is null and later.position = s.position
                and (later.placed_at > s.placed_at
                     or (later.placed_at = s.placed_at and later.place_id = pair.merged)));
update spools s set place_id = pair.kept from ams_place_pairs pair where s.place_id = pair.merged;
update spools s set home_place_id = pair.kept
from ams_place_pairs pair where s.home_place_id = pair.merged;
update drying_entries e set place_id = pair.kept
from ams_place_pairs pair where e.place_id = pair.merged;
update printers p set place_id = pair.kept from ams_place_pairs pair where p.place_id = pair.merged;

-- Neither place's applied reports carry over: the printer's current report of each position is
-- applied to the merged place once more, so it holds what the AMS reports now. A move a person
-- made after the printer saw a position still wins, as for any report.
delete from printer_reports_applied a using ams_place_pairs pair
where a.place_id in (pair.kept, pair.merged);

-- A climate binding moves only when the kept place has none.
update place_climate_bindings b set place_id = pair.kept
from ams_place_pairs pair
where b.place_id = pair.merged
    and not exists (select 1 from place_climate_bindings k where k.place_id = pair.kept);

delete from places p using ams_place_pairs pair where p.id = pair.merged;

update places p set unit_serial = pair.unit_serial, unit_model = pair.unit_model,
    position_count = pair.position_count
from ams_place_pairs pair where p.id = pair.kept;
