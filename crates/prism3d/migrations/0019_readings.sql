-- Sampled readings for the history graphs (ADR 0013, #89): Prism3D's own series, keyed as the
-- card names them, never the printer's payload. Samples past the retention period are deleted,
-- and removing a printer deletes its samples.

create table readings (
    printer_id uuid not null references printers (id) on delete cascade,
    at timestamptz not null,
    series text not null,
    value double precision not null,
    target double precision,
    primary key (printer_id, series, at)
);

create index readings_printer_at_idx on readings (printer_id, at);
