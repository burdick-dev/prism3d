-- Every change to what the workshop shows of a printer is announced on `printer_changes`
-- (ADR 0020). A trigger sends the notice, so it goes in the same transaction as the change,
-- whoever wrote it: a session's poll, a person's edit, a job starting or ending. Postgres delivers
-- a notice only when its transaction commits.
--
-- A notice is `printer:` with the printer's id, when what the card shows may have changed, or
-- `sampled:` with the printer's id, when its history graphs have a new sample. It names what
-- changed and never its content: the stream reads the printer as it now is.

create function notify_printer_change(kind text, id uuid) returns void
language sql volatile as $$
    select pg_notify('printer_changes', kind || ':' || id::text);
$$;

-- A poll that finds the printer as it was rewrites the row unchanged: that is no change, and is
-- never announced. In a row trigger, `old` is null for an insert and `new` for a delete.
create function printer_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform notify_printer_change('printer', coalesce(new.id, old.id));
    return null;
end
$$;

create trigger printers_changed after insert or update or delete on printers
    for each row execute function printer_changed();

-- The card shows when its current job started, which is the job's row.
create function printer_job_changed() returns trigger
language plpgsql as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform notify_printer_change('printer', coalesce(new.printer_id, old.printer_id));
    return null;
end
$$;

create trigger printer_jobs_changed after insert or update or delete on jobs
    for each row execute function printer_job_changed();

-- A sample adds a row per series: one notice per printer is enough.
create function printer_sampled() returns trigger
language plpgsql as $$
begin
    perform notify_printer_change('sampled', printer_id) from (select distinct printer_id from added) printers;
    return null;
end
$$;

create trigger readings_sampled after insert on readings
    referencing new table as added
    for each statement execute function printer_sampled();

-- Readings deleted change a graph too: an edit that points a printer at another machine clears
-- what the last one read, and the oldest are pruned as each sample is kept.
create function printer_readings_removed() returns trigger
language plpgsql as $$
begin
    perform notify_printer_change('sampled', printer_id) from (select distinct printer_id from removed) printers;
    return null;
end
$$;

create trigger readings_removed after delete on readings
    referencing old table as removed
    for each statement execute function printer_readings_removed();
