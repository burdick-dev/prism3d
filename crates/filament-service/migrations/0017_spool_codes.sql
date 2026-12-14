-- The code a spool shows, on its label and in its address, in place of its number: five
-- characters from capital letters and digits without 0, O, 1, I and L, so none is read as
-- another. The number stays, unseen, for the Spoolman-compatible API (ADR 0014). Every spool here
-- gets a new code, imported ones too. A shipped migration is never edited; a change is a new file.

-- The codes of deleted spools. A code is never given to another spool, so an old label or an
-- open page can only ever open the spool it was made for, or nothing.
create table retired_spool_codes (
    code text primary key
);

-- A code no spool has had. It has at least one letter, so an address of only digits is always an
-- old number and never a code. It tries again while the one it drew is taken, so the default can
-- fill the column without the inserts retrying. Two inserts drawing the same unused code at the
-- same moment, about one in 28 million, are left to the unique index, which refuses the second.
create function spool_code() returns text
language plpgsql volatile as $$
declare
    alphabet constant text := 'ABCDEFGHJKMNPQRSTUVWXYZ23456789';
    drawn text;
begin
    loop
        drawn := '';
        for i in 1..5 loop
            drawn := drawn || substr(alphabet, 1 + floor(random() * length(alphabet))::int, 1);
        end loop;
        exit when drawn ~ '[A-Z]'
            and not exists (select 1 from spools where code = drawn)
            and not exists (select 1 from retired_spool_codes where code = drawn);
    end loop;
    return drawn;
end
$$;

alter table spools add column code text;
create unique index spools_code on spools (code);

-- One spool at a time, so each draw sees the codes already given.
do $$
declare
    spool uuid;
begin
    for spool in select id from spools order by number loop
        update spools set code = spool_code() where id = spool;
    end loop;
end
$$;

alter table spools alter column code set not null;
alter table spools alter column code set default spool_code();
alter table spools add constraint spools_code_shape
    check (code ~ '^[A-HJKMNP-Z2-9]{5}$' and code ~ '[A-Z]');

-- A deleted spool's code is retired, and no spool may take a retired code.
create function retire_spool_code() returns trigger
language plpgsql as $$
begin
    insert into retired_spool_codes (code) values (old.code) on conflict do nothing;
    return old;
end
$$;

create trigger spools_retire_code after delete on spools
    for each row execute function retire_spool_code();

create function refuse_retired_spool_code() returns trigger
language plpgsql as $$
begin
    if exists (select 1 from retired_spool_codes where code = new.code) then
        raise exception 'spool code % belonged to a deleted spool', new.code
            using errcode = 'unique_violation';
    end if;
    return new;
end
$$;

create trigger spools_refuse_retired_code before insert or update of code on spools
    for each row execute function refuse_retired_spool_code();
