-- First separated workshop schema. See ../migration-history/README.md.
-- Inventory IDs are opaque references; Machines neither validates nor cascades them.
create table printers (
    id uuid primary key,
    name text not null check (length(btrim(name)) > 0),
    place_id uuid,
    created_at timestamptz not null default now()
);

create table jobs (
    id uuid primary key,
    printer_id uuid not null references printers (id),
    created_at timestamptz not null default now()
);

create table job_events (
    id uuid primary key,
    job_id uuid not null references jobs (id),
    kind text not null check (kind in ('started', 'paused', 'failed', 'finished', 'filament_used')),
    occurred_at timestamptz not null,
    spool_id uuid,
    weight_grams numeric(12, 3),
    created_at timestamptz not null default now(),
    constraint job_events_filament_used check (
        (
            kind = 'filament_used'
            and spool_id is not null
            and weight_grams is not null
            and weight_grams > 0
        )
        or (
            kind <> 'filament_used'
            and spool_id is null
            and weight_grams is null
        )
    )
);

create index job_events_job_id_idx on job_events (job_id);
