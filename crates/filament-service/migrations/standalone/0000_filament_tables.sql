-- Filament's part of 0001_workshop, before the first shared Filament migration.
-- Do not adopt an existing workshop, even one that hasn't reached 0012 yet.
do $$
begin
    if exists (select 1 from pg_tables
               where schemaname = current_schema() and tablename <> '_filament_migrations') then
        raise exception 'standalone Filament requires an empty schema';
    end if;
end
$$;

create table places (
    id uuid primary key,
    kind text not null check (kind in ('shelf', 'printer', 'dryer', 'used')),
    name text not null check (length(btrim(name)) > 0),
    created_at timestamptz not null default now(),
    constraint places_id_kind_key unique (id, kind)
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

create index spools_place_id_idx on spools (place_id);
create index drying_entries_place_id_idx on drying_entries (place_id);
