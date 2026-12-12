-- Where a printer can hold a spool, and what it reports there (ADR 0019): each position of each AMS
-- unit, and each external holder. The printer service is the only writer; the filament service
-- reads it to keep AMS units and external holders as places. Removing a printer deletes its rows.

create table printer_positions (
    printer_id uuid not null references printers (id) on delete cascade,
    -- Stable for the printer: `ams:<unit id>` for an AMS unit, `external` or `external:<key>`
    -- for an external holder.
    holder text not null,
    -- The printer's own id for the AMS unit, and its serial and model when it reports them. Null
    -- for an external holder.
    unit_id integer,
    unit_serial text,
    unit_model text,
    -- An external holder's name as a person reads it, such as "External left". Null for an AMS.
    label text,
    -- From 1 within the AMS; 1 for an external holder.
    position integer not null check (position > 0),
    -- False once a printer that answers stops reporting it, such as an AMS unplugged. The row
    -- stays, with what it last held.
    attached boolean not null default true,
    -- What the printer reports in it. A position with nothing loaded has only `loaded`.
    loaded boolean not null default false,
    material text,
    color text,
    brand text,
    product text,
    tag_kind text,
    tag text,
    -- When the printer first reported what is in it now. It changes only when that changes.
    seen_at timestamptz not null default now(),
    primary key (printer_id, holder, position),
    check ((unit_id is null) = (label is not null)),
    check ((tag_kind is null) = (tag is null))
);
