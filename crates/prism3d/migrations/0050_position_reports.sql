alter table printer_positions
    -- The printer's percentage for the loaded spool, null when unknown or empty.
    add column remaining double precision,
    -- The printer cannot tell whether the holder is empty.
    add column unreported boolean not null default false;

-- Places can change without the spool in a position changing.
create or replace function printer_position_note_changed() returns trigger
language plpgsql as $$
begin
    if tg_op <> 'UPDATE' or
        (old.note, old.attached, old.unit_serial, old.loaded, old.material, old.color,
         old.brand, old.product, old.tag_kind, old.tag, old.remaining, old.unreported)
        is distinct from
        (new.note, new.attached, new.unit_serial, new.loaded, new.material, new.color,
         new.brand, new.product, new.tag_kind, new.tag, new.remaining, new.unreported)
    then
        perform pg_notify('filament_changes', 'places:');
    end if;
    return null;
end
$$;

-- An existing PrusaLink holder is not an empty report, even before the next poll.
update printer_positions pp set unreported = true
from printers p
where pp.printer_id = p.id and p.protocol = 'prusalink' and pp.holder = 'external';

-- Places shows job state only while the printer is available. Its last positions
-- stay on file when it stops answering, and offline_since is history after recovery.
create function printer_place_status_changed() returns trigger
language plpgsql as $$
begin
    perform pg_notify('filament_changes', 'places:');
    return null;
end
$$;

create trigger printers_place_status_changed
    after update of status, job_state on printers
    for each row when (
        (old.status is distinct from 'unavailable') <>
        (new.status is distinct from 'unavailable')
        or (new.status is distinct from 'unavailable' and old.job_state is distinct from new.job_state)
    ) execute function printer_place_status_changed();
