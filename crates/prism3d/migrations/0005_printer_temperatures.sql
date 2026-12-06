-- Current nozzle and bed readings. A shipped migration is never edited; a change is a new file.

alter table printers
    add column nozzle_temp double precision,
    add column bed_temp double precision;
