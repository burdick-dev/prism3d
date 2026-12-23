-- Workshop records. A shipped migration is never edited; a change is a new file.

create table places (
    id uuid primary key,
    kind text not null check (kind in ('shelf', 'printer', 'dryer', 'used')),
    name text not null check (length(btrim(name)) > 0),
    created_at timestamptz not null default now(),
    constraint places_id_kind_key unique (id, kind)
);

create table printers (
    id uuid primary key,
    name text not null check (length(btrim(name)) > 0),
    place_id uuid references places (id),
    created_at timestamptz not null default now()
);

create table spools (
    id uuid primary key,
    place_id uuid references places (id),
    seller text,
    price numeric(12, 2),
    currency text,
    remaining_weight_grams numeric(12, 3) not null,
    catalog_id uuid,
    created_at timestamptz not null default now(),
    constraint spools_remaining_weight_nonnegative check (remaining_weight_grams >= 0),
    constraint spools_price_nonnegative check (price is null or price >= 0),
    constraint spools_price_currency check (
        (price is null and currency is null)
        or (
            price is not null
            and currency is not null
            and currency ~ '^[A-Z]{3}$'
        )
    )
);

create table drying_entries (
    id uuid primary key,
    place_id uuid not null,
    place_kind text not null default 'dryer' check (place_kind = 'dryer'),
    started_at timestamptz not null,
    temperature_celsius integer,
    duration_seconds bigint not null,
    created_at timestamptz not null default now(),
    constraint drying_entries_temperature_positive check (
        temperature_celsius is null or temperature_celsius > 0
    ),
    constraint drying_entries_duration_positive check (duration_seconds > 0),
    constraint drying_entries_place_is_dryer foreign key (place_id, place_kind) references places (id, kind)
);

create table drying_entry_spools (
    drying_entry_id uuid not null references drying_entries (id) on delete cascade,
    spool_id uuid not null references spools (id),
    primary key (drying_entry_id, spool_id)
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
    spool_id uuid references spools (id),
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

create index spools_place_id_idx on spools (place_id);
create index job_events_job_id_idx on job_events (job_id);
create index drying_entries_place_id_idx on drying_entries (place_id);
