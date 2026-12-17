-- The code that names a place (ADR 0021): three characters from the spool codes' alphabet,
-- capitals and digits without 0, O, 1, I and L. Requests, answers, the change stream, a place's
-- page address and its label name a place by its code. The id stays the key other rows point at,
-- inside the service. A shipped migration is never edited; a change is a new file.

-- The codes of deleted places. A code is never given to another place, so an old label or an open
-- page can only ever open the place it was made for, or nothing.
create table retired_place_codes (
    code text primary key
);

-- A code no place has had. It tries again while the one it drew is taken, so the default can fill
-- the column without the inserts retrying. Two inserts drawing the same unused code at the same
-- moment are left to the unique index, which refuses the second.
create function place_code() returns text
language plpgsql volatile as $$
declare
    alphabet constant text := 'ABCDEFGHJKMNPQRSTUVWXYZ23456789';
    drawn text;
begin
    loop
        drawn := '';
        for i in 1..3 loop
            drawn := drawn || substr(alphabet, 1 + floor(random() * length(alphabet))::int, 1);
        end loop;
        exit when not exists (select 1 from places where code = drawn)
            and not exists (select 1 from retired_place_codes where code = drawn);
    end loop;
    return drawn;
end
$$;

alter table places add column code text;
create unique index places_code on places (code);

-- One place at a time, so each draw sees the codes already given.
do $$
declare
    place uuid;
begin
    for place in select id from places loop
        update places set code = place_code() where id = place;
    end loop;
end
$$;

alter table places alter column code set not null;
alter table places alter column code set default place_code();
alter table places add constraint places_code_shape check (code ~ '^[A-HJKMNP-Z2-9]{3}$');

-- A deleted place's code is retired, and no place may take a retired code.
create function retire_place_code() returns trigger
language plpgsql as $$
begin
    insert into retired_place_codes (code) values (old.code) on conflict do nothing;
    return old;
end
$$;

create trigger places_retire_code after delete on places
    for each row execute function retire_place_code();

create function refuse_retired_place_code() returns trigger
language plpgsql as $$
begin
    if exists (select 1 from retired_place_codes where code = new.code) then
        raise exception 'place code % belonged to a deleted place', new.code
            using errcode = 'unique_violation';
    end if;
    return new;
end
$$;

create trigger places_refuse_retired_code before insert or update of code on places
    for each row execute function refuse_retired_place_code();

-- The change stream (0018) names a place by its code, as the app's pages read it. A place deleted
-- in the same transaction announces its own code; a row that points at it then names none.
create function changed_place_code(place uuid) returns text
language sql stable as $$
    select code from places where id = place;
$$;

create or replace function place_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change('places', old.code, new.code);
    return null;
end
$$;

create or replace function place_part_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change(
        'places', changed_place_code(old.place_id), changed_place_code(new.place_id));
    return null;
end
$$;

create or replace function drying_entry_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform notify_filament_change('drying', s.code)
        from drying_entry_spools d join spools s on s.id = d.spool_id
        where d.drying_entry_id = coalesce(new.id, old.id);
    perform announce_filament_change(
        'places', changed_place_code(old.place_id), changed_place_code(new.place_id));
    return null;
end
$$;
