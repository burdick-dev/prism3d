-- A note about a position that the printer's report cannot settle (#181): an H3C's PrintTool 1
-- reads the same whether its spool is in slot 1's bypass or on the external holder, so its
-- position says the spool may be on the external holder. A code the filament service passes on
-- and the app words; null for most positions.

alter table printer_positions add column note text;

-- Places shows the note under a position, and only while the unit is attached. A note or an
-- attachment that changes announces "any place" on the filament service's change stream, so a
-- page showing Places reads again; a report that leaves both as they were announces nothing, as
-- every poll rewrites these rows. This is the notice `places:` of the filament service's
-- migration 0018, sent by name so this migration does not depend on that service's functions.
create function printer_position_note_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and (old.note, old.attached) is not distinct from (new.note, new.attached)
    then
        return null;
    end if;
    if coalesce(old.note, new.note) is not null then
        perform pg_notify('filament_changes', 'places:');
    end if;
    return null;
end
$$;

create trigger printer_positions_note_changed
    after insert or update or delete on printer_positions
    for each row execute function printer_position_note_changed();
