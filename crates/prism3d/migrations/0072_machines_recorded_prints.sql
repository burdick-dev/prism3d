-- Machines already keeps each qualifying job and the exact observed binding.
-- Add replay order, not a second copy of those facts. The migration does not
-- backfill: legacy recording times do not establish commit order.
create table machines_print_stream (
    singleton boolean primary key default true check (singleton),
    source uuid not null default gen_random_uuid(),
    generation uuid not null default gen_random_uuid(),
    tail bigint not null default 0 check (tail >= 0)
);
insert into machines_print_stream default values;

alter table jobs add column print_position bigint check (print_position > 0);
create unique index jobs_print_position on jobs (print_position) where print_position is not null;

create function order_qualified_print() returns trigger language plpgsql as $$
begin
    if old.print_position is not null then
        -- An existing position always denotes the same immutable observation.
        if row(new.id, new.observed_printer_id, new.observed_binding, new.recorded_at,
               new.recording_threshold, new.print_position)
           is distinct from
           row(old.id, old.observed_printer_id, old.observed_binding, old.recorded_at,
               old.recording_threshold, old.print_position) then
            raise exception 'qualified print evidence is immutable';
        end if;
        return new;
    end if;
    if new.print_position is not null then
        raise exception 'print positions are assigned by Machines when a job qualifies';
    end if;
    -- Some older job rows lack an exact observed machine binding. They may
    -- still qualify for the compatibility view, never for the v1 feed.
    -- OLD is null for an insert, which is also a first qualification.
    if old.recorded_at is null and new.recorded_at is not null
       and new.observed_binding is not null then
        -- Row lock held until the job transaction commits or rolls back;
        -- a later commit cannot jump past an allocated position.
        update machines_print_stream set tail = tail + 1 where singleton
        returning tail into strict new.print_position;
    end if;
    return new;
end
$$;

create trigger jobs_order_qualified_print before insert or update of
    id, recorded_at, recording_threshold, observed_printer_id, observed_binding, print_position
on jobs for each row execute function order_qualified_print();
