-- The code a place shows, on its label and in its address (ADR 0021): three characters from the
-- spool codes' alphabet, capitals and digits without 0, O, 1, I and L. Its length tells it from a
-- spool's code. The id stays the place's key, and the app's API still takes it. A shipped
-- migration is never edited; a change is a new file.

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
    for place in select id from places order by position, id loop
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
