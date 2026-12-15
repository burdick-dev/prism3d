-- Every change to what the filament app shows is announced on `filament_changes` (ADR 0020). A
-- trigger sends the notice, so it goes in the same transaction as the change, whoever wrote it: a
-- person's edit, a printer report, used filament or AMS drying. Postgres delivers a notice only
-- when its transaction commits, and never one from a rolled-back transaction.
--
-- A notice is `kind:id`, naming what changed and never its content: `spools:` with a spool's code,
-- `places:` with a place's id, `drying:` with a spool's code, and `reusable:` with no id, which
-- means any of that kind.
--
-- An update announces the row as it was and as it is, so a row moved to another spool, place or
-- dryer is announced on both. An update that leaves the row as it was is no change and is never
-- announced: the printers' place sync rewrites rows each time a page reads them, and announcing
-- that would have the page read again, forever. In a row trigger, `old` is null for an insert and
-- `new` is null for a delete.

create function notify_filament_change(kind text, id text) returns void
language sql volatile as $$
    select pg_notify('filament_changes', kind || ':' || coalesce(id, ''));
$$;

-- Announces `was` and `now`, each once, leaving out either that is null.
create function announce_filament_change(kind text, was text, now text) returns void
language sql volatile as $$
    select notify_filament_change(kind, id)
        from (select distinct id from unnest(array[was, now]) as id where id is not null) ids;
$$;

-- A spool's code, or null when its row is already gone, as when a spool's history is deleted
-- with it: the spool's own delete was announced.
create function changed_spool_code(spool uuid) returns text
language sql stable as $$
    select code from spools where id = spool;
$$;

-- A drying run lists each of its spools' colors, so a spool's new color changes the runs of the
-- spools dried with it.
create function announce_dried_with(was spools, now spools) returns void
language sql volatile as $$
    select notify_filament_change('drying', s.code)
        from drying_entry_spools mine
        join drying_entry_spools other on other.drying_entry_id = mine.drying_entry_id
        join spools s on s.id = other.spool_id
        where mine.spool_id = now.id and other.spool_id <> now.id
            and (was.details, was.details_edited) is distinct from (now.details, now.details_edited);
$$;

create function spools_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change('spools', old.code, new.code);
    perform announce_dried_with(old, new);
    return null;
end
$$;

create trigger spools_changed after insert or update or delete on spools
    for each row execute function spools_changed();

-- A spool's history, tags and prints show on its page: a change to them is a change to the spool.
create function spool_part_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change(
        'spools', changed_spool_code(old.spool_id), changed_spool_code(new.spool_id));
    return null;
end
$$;

create trigger spool_events_changed after insert or update or delete on spool_events
    for each row execute function spool_part_changed();
create trigger spool_tags_changed after insert or update or delete on spool_tags
    for each row execute function spool_part_changed();
create trigger spool_prints_changed after insert or update or delete on spool_prints
    for each row execute function spool_part_changed();

create function place_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change('places', old.id::text, new.id::text);
    return null;
end
$$;

create trigger places_changed after insert or update or delete on places
    for each row execute function place_changed();

create function place_part_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change('places', old.place_id::text, new.place_id::text);
    return null;
end
$$;

create trigger place_climate_bindings_changed
    after insert or update or delete on place_climate_bindings
    for each row execute function place_part_changed();

-- A drying run shows on each of its spools' pages and on its dryer. A run is recorded or corrected
-- in its own row, and its spools are listed in `drying_entry_spools`.
create function drying_entry_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform notify_filament_change('drying', s.code)
        from drying_entry_spools d join spools s on s.id = d.spool_id
        where d.drying_entry_id = coalesce(new.id, old.id);
    perform announce_filament_change('places', old.place_id::text, new.place_id::text);
    return null;
end
$$;

create trigger drying_entries_changed after insert or update or delete on drying_entries
    for each row execute function drying_entry_changed();

create function drying_spool_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change(
        'drying', changed_spool_code(old.spool_id), changed_spool_code(new.spool_id));
    return null;
end
$$;

create trigger drying_entry_spools_changed after insert or update or delete on drying_entry_spools
    for each row execute function drying_spool_changed();

create function reusable_spool_types_changed() returns trigger
language plpgsql as $$
begin
    perform notify_filament_change('reusable', null);
    return null;
end
$$;

create trigger reusable_spool_types_changed
    after insert or update or delete on reusable_spool_types
    for each statement execute function reusable_spool_types_changed();
