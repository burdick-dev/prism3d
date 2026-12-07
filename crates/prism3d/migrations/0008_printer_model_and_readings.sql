-- The chosen model, every toolhead, the chamber, the job's elapsed time, and the loaded slots.
-- A shipped migration is never edited; a change is a new file.

alter table printers
    add column model text,
    add column toolheads jsonb,
    add column chamber_temp double precision,
    add column print_duration double precision,
    add column slots jsonb;
