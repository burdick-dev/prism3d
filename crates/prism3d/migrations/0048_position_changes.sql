-- Places also shows unclaimed tags, mismatches and detached units. These can change
-- without moving a spool or changing a position note. Unchanged polls stay quiet.
create or replace function printer_position_note_changed() returns trigger
language plpgsql as $$
begin
    if tg_op <> 'UPDATE' or
        (old.note, old.attached, old.unit_serial, old.loaded, old.material, old.color,
         old.brand, old.product, old.tag_kind, old.tag)
        is distinct from
        (new.note, new.attached, new.unit_serial, new.loaded, new.material, new.color,
         new.brand, new.product, new.tag_kind, new.tag)
    then
        perform pg_notify('filament_changes', 'places:');
    end if;
    return null;
end
$$;
