-- The code a spool shows, on its label and in its address, in place of its number: five
-- characters from capital letters and digits without 0, O, 1, I and L, so none is read as
-- another. The number stays, unseen, for the Spoolman-compatible API (ADR 0014). Every spool here
-- gets a new code, imported ones too. A shipped migration is never edited; a change is a new file.

-- A code no spool has. It tries again while the one it drew is taken, so the default can fill the
-- column without the inserts retrying. Two inserts drawing the same unused code at the same
-- moment, about one in 28 million, are left to the unique index, which refuses the second.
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
        exit when not exists (select 1 from spools where code = drawn);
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
alter table spools add constraint spools_code_shape check (code ~ '^[A-HJKMNP-Z2-9]{5}$');
