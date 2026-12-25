-- Browser invalidations, not the durable Machines feeds. Each reader keeps
-- its own position; reading a change cannot take it away from another reader.
create table printer_change_outbox (
    id uuid primary key default gen_random_uuid(),
    position bigint unique,
    kind text not null check (kind in ('printer', 'sampled')),
    printer_id uuid not null
);

create table printer_change_tail (
    singleton boolean primary key default true check (singleton),
    position bigint not null default 0
);
insert into printer_change_tail default values;

-- A sequence can skip rolled-back writes or let a later commit overtake an
-- earlier position. Take the transactional tail lock only at commit, after
-- the writer has finished its work, and hold it until the rows are visible.
create function order_printer_change() returns trigger language plpgsql as $$
declare
    next_position bigint;
begin
    update printer_change_tail set position = position + 1 where singleton
        returning position into strict next_position;
    update printer_change_outbox set position = next_position where id = new.id;
    delete from printer_change_outbox where position <= next_position - 1024;
    return null;
end
$$;

create constraint trigger order_printer_change after insert on printer_change_outbox
    deferrable initially deferred for each row execute function order_printer_change();

-- Preserve the baseline triggers' no-op filtering and statement-level
-- sampling. A historical job with no printer has no fleet card to refresh.
create or replace function notify_printer_change(kind text, id uuid) returns void
language sql volatile strict as $$
    insert into printer_change_outbox (kind, printer_id) values ($1, $2);
$$;
