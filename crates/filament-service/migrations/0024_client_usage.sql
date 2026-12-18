-- Filament a public API client reports a print used (#123 step 6, ADR 0021). A client such as
-- Moonraker or OctoPrint reports grams, or a length, against a spool, optionally for a print of
-- its own. Reports with the same print id add up to one print in the spool's Recent prints. Print
-- ids and report ids belong to the client that sends them.
-- A shipped migration is never edited; a change is a new file.

-- One print a client reported filament for, on one spool. `grams` is everything its reports said
-- the print used; `taken` is what came off the spool, less once the spool reached 0 g.
create table client_prints (
    id uuid primary key,
    client_id uuid not null references api_clients (id),
    print_ref text not null check (length(print_ref) between 1 and 128),
    spool_id uuid not null references spools (id),
    name text,
    printer text,
    outcome text check (outcome in ('printing', 'finished', 'failed', 'cancelled')),
    grams numeric(12, 3) not null check (grams >= 0),
    taken numeric(12, 3) not null default 0 check (taken >= 0),
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    unique (client_id, print_ref, spool_id)
);

create index client_prints_spool on client_prints (spool_id);

create trigger client_prints_changed after insert or update or delete on client_prints
    for each row execute function spool_part_changed();

-- A report a client sent with its own id, so a retry is answered as the first was and not counted
-- again. What it reported is kept to tell a retry from a different report that reuses the id.
create table client_usage_reports (
    client_id uuid not null references api_clients (id),
    report_ref text not null check (length(report_ref) between 1 and 128),
    spool_id uuid not null references spools (id),
    grams numeric(12, 3) not null check (grams > 0),
    -- The amount as the client sent it, so a retry is recognized without weighing a length again.
    amount double precision not null,
    amount_unit text not null check (amount_unit in ('g', 'mm')),
    print_ref text,
    created_at timestamptz not null default now(),
    primary key (client_id, report_ref)
);

-- `usage_reported` goes into the spool's history, with the client, the print and the grams.
alter table spool_events drop constraint spool_events_kind_check;
alter table spool_events add constraint spool_events_kind_check check (
    kind in (
        'added', 'edited', 'weighed', 'holder', 'used_up', 'archived', 'restored', 'moved',
        'tag_added', 'tag_removed', 'details_updated', 'linked', 'removed', 'unremoved', 'took_over',
        'usage_reported'
    )
);
