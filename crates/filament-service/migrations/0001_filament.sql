-- Filament inventory, shared by the workshop, standalone and Supervisor releases.
-- Its first installation starts from an empty database owned by Filament.
do $$
begin
    if exists (select from pg_tables
               where schemaname = current_schema() and tablename <> '_sqlx_migrations') then
        raise exception 'Filament requires an empty database';
    end if;
end
$$;

create function spool_code() returns text
    language plpgsql
    as $$
declare
    alphabet constant text := 'ABCDEFGHJKMNPQRSTUVWXYZ23456789';
    drawn text;
begin
    loop
        drawn := '';
        for i in 1..5 loop
            drawn := drawn || substr(alphabet, 1 + floor(random() * length(alphabet))::int, 1);
        end loop;
        exit when drawn ~ '[A-Z]'
            and not exists (select 1 from spools where code = drawn)
            and not exists (select 1 from retired_spool_codes where code = drawn);
    end loop;
    return drawn;
end
$$;

create function place_code() returns text
    language plpgsql
    as $$
declare
    alphabet constant text := 'ABCDEFGHJKMNPQRSTUVWXYZ23456789';
    drawn text;
begin
    loop
        drawn := '';
        for i in 1..3 loop
            drawn := drawn || substr(alphabet, 1 + floor(random() * length(alphabet))::int, 1);
        end loop;
        exit when not exists (select 1 from places where code = drawn)
            and not exists (select 1 from retired_place_codes where code = drawn);
    end loop;
    return drawn;
end
$$;

-- Permanent labels, stock and places.

create table retired_spool_codes (
    code text not null,
    constraint retired_spool_codes_pkey primary key (code)
);

create table retired_place_codes (
    code text not null,
    constraint retired_place_codes_pkey primary key (code)
);

create table reusable_spool_types (
    id uuid not null,
    name text not null,
    empty_weight_grams numeric(12, 3) not null,
    created_at timestamptz default now() not null,
    constraint reusable_spool_types_empty_weight_grams_check check ((empty_weight_grams >= (0)::numeric)),
    constraint reusable_spool_types_name_check check ((length(btrim(name)) > 0)),
    constraint reusable_spool_types_pkey primary key (id)
);

create table places (
    id uuid not null,
    kind text not null,
    name text not null,
    created_at timestamptz default now() not null,
    position integer default 0 not null,
    printer_id uuid,
    column_count integer,
    row_count integer,
    dehumidifier boolean default false not null,
    holder text,
    label text,
    unit_id integer,
    unit_serial text,
    unit_model text,
    position_count integer,
    code text default place_code() not null,
    constraint places_ams check (
        (kind = 'ams') = (position_count is not null)
        and (kind = 'ams' or (unit_id is null and unit_serial is null and unit_model is null))
    ),
    constraint places_code_shape check ((code ~ '^[A-HJKMNP-Z2-9]{3}$'::text)),
    constraint places_column_count_check check ((column_count > 0)),
    constraint places_dehumidifier check (((not dehumidifier) or (kind = 'cabinet'::text))),
    constraint places_external check (((kind = 'external'::text) = ((holder is not null) and (label is not null)))),
    constraint places_grid check (((kind = any (array['shelf'::text, 'cabinet'::text])) = ((column_count is not null) and (row_count is not null)))),
    constraint places_kind_check check (kind in ('shelf', 'cabinet', 'dryer', 'ams', 'external', 'used')),
    constraint places_name_check check ((length(btrim(name)) > 0)),
    constraint places_position_count_check check ((position_count > 0)),
    constraint places_printer_kind check (((kind = any (array['ams'::text, 'external'::text])) = (printer_id is not null))),
    constraint places_row_count_check check ((row_count > 0)),
    constraint places_id_kind_key unique (id, kind),
    constraint places_pkey primary key (id)
);

create unique index places_ams_serial on places (unit_serial) where (kind = 'ams'::text) and (unit_serial is not null);
create unique index places_ams_unit on places (printer_id, unit_id) where (kind = 'ams'::text) and (unit_serial is null);
create unique index places_code on places (code);
create unique index places_external_holder on places (printer_id, holder) where kind = 'external'::text;

create table spools (
    id uuid not null,
    place_id uuid,
    seller text,
    price numeric(12, 2),
    currency text,
    remaining_weight_grams numeric(12, 3) not null,
    catalog_id uuid,
    created_at timestamptz default now() not null,
    number bigint generated always as identity,
    starting_weight_grams numeric(12, 3) not null,
    bought_as text not null,
    own_spool_weight_grams numeric(12, 3),
    reusable_spool_type_id uuid,
    bought_on date,
    lot text,
    notes text,
    archived_at timestamptz,
    archive_reason text,
    home_place_id uuid,
    spot_column integer,
    spot_row integer,
    home_column integer,
    home_row integer,
    position integer,
    placed_at timestamptz default now() not null,
    details jsonb,
    details_edited jsonb default '{}'::jsonb not null,
    order_number text,
    code text default spool_code() not null,
    removed_at timestamptz,
    to_choose jsonb,
    on_order boolean default false not null,
    constraint spools_archive_reason check (
        (archived_at is null and archive_reason is null)
        or (archived_at is not null and (remaining_weight_grams = 0 or archive_reason is not null))
    ),
    constraint spools_archive_reason_not_blank check (((archive_reason is null) or (length(btrim(archive_reason)) > 0))),
    constraint spools_bought_as check ((bought_as = any (array['spool'::text, 'cardboard'::text, 'refill'::text]))),
    constraint spools_code_shape check (((code ~ '^[A-HJKMNP-Z2-9]{5}$'::text) and (code ~ '[A-Z]'::text))),
    constraint spools_details_check check (((details is null) or (jsonb_typeof(details) = 'object'::text))),
    constraint spools_details_edited_check check ((jsonb_typeof(details_edited) = 'object'::text)),
    constraint spools_home_column_check check ((home_column > 0)),
    constraint spools_home_row_check check ((home_row > 0)),
    constraint spools_home_spot check (((home_column is null) = (home_row is null))),
    constraint spools_lot_check check (((lot is null) or (length(btrim(lot)) > 0))),
    constraint spools_notes_check check (((notes is null) or (length(btrim(notes)) > 0))),
    constraint spools_on_order_unplaced check (
        not on_order or (
            place_id is null and home_place_id is null and spot_column is null and spot_row is null
            and home_column is null and home_row is null and position is null and archived_at is null
        )
    ),
    constraint spools_one_holder check (((own_spool_weight_grams is null) or (reusable_spool_type_id is null))),
    constraint spools_order_number_check check (((order_number is null) or (length(btrim(order_number)) > 0))),
    constraint spools_own_spool_weight_nonnegative check (((own_spool_weight_grams is null) or (own_spool_weight_grams >= (0)::numeric))),
    constraint spools_position check (((position is null) or (spot_row is null))),
    constraint spools_position_check check ((position > 0)),
    constraint spools_price_currency check (
        (price is null and currency is null)
        or (price is not null and currency is not null and currency ~ '^[A-Z]{3}$')
    ),
    constraint spools_price_nonnegative check (((price is null) or (price >= (0)::numeric))),
    constraint spools_refill_has_no_own_spool check (((bought_as <> 'refill'::text) or (own_spool_weight_grams is null))),
    constraint spools_remaining_weight_nonnegative check ((remaining_weight_grams >= (0)::numeric)),
    constraint spools_removed_used_up check (((removed_at is null) or (archived_at is not null))),
    constraint spools_seller_not_blank check (((seller is null) or (length(btrim(seller)) > 0))),
    constraint spools_spot check (((spot_column is null) = (spot_row is null))),
    constraint spools_spot_column_check check ((spot_column > 0)),
    constraint spools_spot_row_check check ((spot_row > 0)),
    constraint spools_starting_weight_nonnegative check ((starting_weight_grams >= (0)::numeric)),
    constraint spools_to_choose_alone check (((to_choose is null) or ((catalog_id is null) and (details is null)))),
    constraint spools_to_choose_check check (
        to_choose is null or coalesce(
            jsonb_typeof(to_choose -> 'name') = 'string' and length(btrim(to_choose ->> 'name')) > 0,
            false
        )
    ),
    constraint spools_number_key unique (number),
    constraint spools_pkey primary key (id),
    constraint spools_home_place_id_fkey foreign key (home_place_id) references places(id),
    constraint spools_place_id_fkey foreign key (place_id) references places(id),
    constraint spools_reusable_spool_type_id_fkey foreign key (reusable_spool_type_id) references reusable_spool_types(id)
);

create index spools_catalog_id_active on spools (catalog_id) where archived_at is null;
create unique index spools_code on spools (code);
create index spools_on_order on spools (number) where on_order;
create index spools_place_id_idx on spools (place_id);

create table spool_tags (
    id uuid not null,
    spool_id uuid not null,
    kind text not null,
    value text not null,
    created_at timestamptz default now() not null,
    released_at timestamptz,
    constraint spool_tags_kind_check check ((kind = any (array['nfc'::text, 'bambu_rfid'::text]))),
    constraint spool_tags_value_check check ((length(btrim(value)) > 0)),
    constraint spool_tags_pkey primary key (id),
    constraint spool_tags_spool_id_fkey foreign key (spool_id) references spools(id) on delete cascade
);

create unique index spool_tags_linked_once on spool_tags (kind, value) where released_at is null;
create index spool_tags_spool on spool_tags (spool_id);

create table spool_events (
    id uuid not null,
    spool_id uuid not null,
    kind text not null,
    detail jsonb default '{}'::jsonb not null,
    created_at timestamptz default now() not null,
    position bigint generated always as identity,
    constraint spool_events_kind_check check (kind in (
        'added', 'edited', 'weighed', 'holder', 'used_up', 'archived', 'restored', 'moved',
        'tag_added', 'tag_removed', 'details_updated', 'linked', 'removed', 'unremoved',
        'took_over', 'usage_reported', 'received'
    )),
    constraint spool_events_pkey primary key (id),
    constraint spool_events_spool_id_fkey foreign key (spool_id) references spools(id) on delete cascade
);

create index spool_events_spool on spool_events (spool_id, position);

create table spool_imports (
    source text not null,
    source_id text not null,
    spool_id uuid not null,
    imported_at timestamptz default now() not null,
    constraint spool_imports_source_check check ((source = any (array['spoolman'::text, 'filament_profiles'::text]))),
    constraint spool_imports_source_id_check check ((length(btrim(source_id)) > 0)),
    constraint spool_imports_pkey primary key (source, source_id),
    constraint spool_imports_spool_id_fkey foreign key (spool_id) references spools(id) on delete cascade
);

create index spool_imports_spool on spool_imports (spool_id);

-- Machine references are local projections, never foreign keys into Machines.

create table filament_machine_display (
    id uuid not null,
    name text not null,
    model text,
    status text,
    job_state text,
    constraint filament_machine_display_pkey primary key (id)
);

create table filament_slot_display (
    place_id uuid not null,
    printer_id uuid not null,
    holder text not null,
    unit_id integer,
    unit_serial text,
    position integer not null,
    seen_at timestamptz,
    loaded boolean not null,
    tag_kind text,
    tag text,
    material text,
    brand text,
    product text,
    color text,
    remaining float8,
    note text,
    constraint filament_slot_display_position_check check ((position > 0)),
    constraint filament_slot_display_pkey primary key (place_id, position),
    constraint filament_slot_display_place_id_fkey foreign key (place_id) references places(id) on delete cascade,
    constraint filament_slot_display_printer_id_fkey foreign key (printer_id) references filament_machine_display(id) on delete cascade
);

create table filament_job_display (
    id uuid not null,
    name text,
    printer text,
    started_at timestamptz not null,
    ended_at timestamptz,
    state text not null,
    progress float8,
    constraint filament_job_display_pkey primary key (id)
);

create table filament_machines_checkpoints (
    feed text not null,
    source uuid not null,
    generation uuid not null,
    position bigint not null,
    constraint filament_machines_checkpoints_feed_check check ((feed = any (array['materials'::text, 'usage'::text]))),
    constraint filament_machines_checkpoints_position_check check ((position >= 0)),
    constraint filament_machines_checkpoints_pkey primary key (feed)
);

create table filament_occupancy_evidence (
    source uuid not null,
    fact uuid not null,
    revision numeric(20, 0) not null,
    machine uuid not null,
    holder text not null,
    serial text,
    position integer not null,
    observed_at timestamptz not null,
    state text not null,
    tag_kind text,
    tag text,
    place_id uuid,
    spool_id uuid,
    unassigned text,
    constraint filament_occupancy_evidence_state_check check ((state = any (array['detached'::text, 'unreported'::text, 'empty'::text, 'loaded'::text]))),
    constraint filament_occupancy_evidence_unassigned_check check ((unassigned = any (array['occupancy'::text, 'ambiguous'::text, 'spool'::text]))),
    constraint filament_occupancy_evidence_pkey primary key (source, fact)
);

create index filament_occupancy_position on filament_occupancy_evidence (machine, holder, position, observed_at);
create index filament_occupancy_tag on filament_occupancy_evidence (tag_kind, tag, observed_at);

create table filament_placement_visits (
    id bigint generated always as identity,
    spool_id uuid not null,
    place_id uuid not null,
    position integer,
    entered_at timestamptz not null,
    left_at timestamptz,
    constraint filament_placement_visits_pkey primary key (id)
);

create unique index filament_open_placement on filament_placement_visits (spool_id) where left_at is null;
create index filament_place_visits on filament_placement_visits (place_id, position, entered_at);

create table printer_reports_applied (
    place_id uuid not null,
    position integer not null,
    seen_at timestamptz not null,
    constraint printer_reports_applied_position_check check ((position > 0)),
    constraint printer_reports_applied_pkey primary key (place_id, position),
    constraint printer_reports_applied_place_id_fkey foreign key (place_id) references places(id) on delete cascade
);

create table spool_prints (
    job_id uuid not null,
    holder text not null,
    position integer not null,
    spool_id uuid,
    grams numeric(12, 3),
    taken numeric(12, 3) default 0 not null,
    usage_at timestamptz,
    settled boolean default false not null,
    created_at timestamptz default now() not null,
    charged_net_grams numeric(12, 3),
    usage_source uuid,
    usage_fact uuid,
    usage_evidence jsonb,
    attribution_revision uuid,
    attribution_gap text,
    constraint spool_prints_attribution_gap_check check ((attribution_gap = any (array['occupancy'::text, 'ambiguous'::text, 'spool'::text]))),
    constraint spool_prints_charged_net_grams_check check ((charged_net_grams > (0)::numeric)),
    constraint spool_prints_grams_check check ((grams >= (0)::numeric)),
    constraint spool_prints_position_check check ((position > 0)),
    constraint spool_prints_taken_check check ((taken >= (0)::numeric)),
    constraint spool_prints_pkey primary key (job_id, holder, position),
    constraint spool_prints_usage_fact unique (usage_source, usage_fact),
    constraint spool_prints_spool_id_fkey foreign key (spool_id) references spools(id)
);

create index filament_usage_waiting_occupancy on spool_prints (holder, position, usage_at) where attribution_gap = 'occupancy'::text;
create index spool_prints_spool on spool_prints (spool_id);

create table filament_usage_reconcile (
    usage_source uuid not null,
    usage_fact uuid not null,
    constraint filament_usage_reconcile_pkey primary key (usage_source, usage_fact),
    constraint filament_usage_reconcile_usage_source_usage_fact_fkey foreign key (usage_source, usage_fact) references spool_prints(usage_source, usage_fact) on delete cascade
);

create table filament_inventory_history (
    singleton boolean default true not null,
    source uuid default gen_random_uuid() not null,
    generation uuid default gen_random_uuid() not null,
    revision bigint default 0 not null,
    receipts_fenced boolean default false not null,
    constraint filament_inventory_history_revision_check check ((revision >= 0)),
    constraint filament_inventory_history_singleton_check check (singleton),
    constraint filament_inventory_history_pkey primary key (singleton)
);

create table filament_ledger_receipts (
    operation uuid not null,
    principal uuid not null,
    intent jsonb not null,
    receipt jsonb not null,
    constraint filament_ledger_receipts_pkey primary key (operation)
);

-- Place bindings and current readings stay with the inventory they describe.

create table place_climate_bindings (
    place_id uuid not null,
    revision uuid not null,
    device_id text not null,
    device_name text not null,
    source text not null,
    source_id uuid not null,
    humidity text,
    temperature text,
    power text,
    energy text,
    constraint place_climate_bindings_check check ((num_nonnulls(humidity, temperature, power, energy) > 0)),
    constraint place_climate_bindings_pkey primary key (place_id, device_id),
    constraint place_climate_bindings_place_id_revision_key unique (place_id, revision),
    constraint place_climate_bindings_place_id_fkey foreign key (place_id) references places(id) on delete cascade
);

create unique index place_energy on place_climate_bindings (place_id) where energy is not null;
create unique index place_humidity on place_climate_bindings (place_id) where humidity is not null;
create unique index place_power on place_climate_bindings (place_id) where power is not null;
create unique index place_temperature on place_climate_bindings (place_id) where temperature is not null;

create table place_sensor_observations (
    place_id uuid not null,
    revision uuid not null,
    role text not null,
    entity_id text not null,
    source_id uuid not null,
    value float8,
    unit text,
    observed_at timestamptz default clock_timestamp() not null,
    constraint place_sensor_observations_pkey primary key (place_id, role),
    constraint place_sensor_observations_place_id_fkey foreign key (place_id) references places(id) on delete cascade
);

-- Drying history, detector inbox and assisted runs.

create table dryer_settings (
    place_id uuid not null,
    enabled_at timestamptz default clock_timestamp() not null,
    start_watts float8 not null,
    standby_watts float8 not null,
    start_seconds integer not null,
    stop_seconds integer not null,
    detector jsonb not null,
    tracking boolean default false not null,
    constraint dryer_settings_check check (((standby_watts >= (0)::float8) and (start_watts > standby_watts) and (start_watts <= (100000)::float8))),
    constraint dryer_settings_start_seconds_check check (((start_seconds >= 1) and (start_seconds <= 86400))),
    constraint dryer_settings_stop_seconds_check check (((stop_seconds >= 1) and (stop_seconds <= 86400))),
    constraint dryer_settings_pkey primary key (place_id),
    constraint dryer_settings_place_id_fkey foreign key (place_id) references places(id) on delete cascade
);

create table dryer_visits (
    place_id uuid not null,
    spool_id uuid not null,
    arrived_at timestamptz default clock_timestamp() not null,
    left_at timestamptz,
    constraint dryer_visits_place_id_fkey foreign key (place_id) references dryer_settings(place_id) on delete cascade,
    constraint dryer_visits_spool_id_fkey foreign key (spool_id) references spools(id) on delete cascade
);

create unique index dryer_occupant on dryer_visits (place_id, spool_id) where left_at is null;

create table dryer_samples (
    seq bigint generated always as identity,
    place_id uuid not null,
    at timestamptz not null,
    meter uuid not null,
    watts float8,
    energy_meter uuid,
    kwh float8,
    constraint dryer_samples_pkey primary key (seq),
    constraint dryer_samples_place_id_fkey foreign key (place_id) references dryer_settings(place_id) on delete cascade
);

create index dryer_samples_time on dryer_samples (place_id, at, seq);

create table dryer_sessions (
    id uuid not null,
    place_id uuid not null,
    meter_revision uuid,
    revision uuid default gen_random_uuid() not null,
    detected_start timestamptz,
    detected_end timestamptz,
    last_reading timestamptz,
    started_at timestamptz not null,
    ended_at timestamptz,
    peak_watts float8,
    energy_kwh float8,
    corrected boolean default false not null,
    reason text,
    suggestions jsonb default '[]'::jsonb not null,
    target_temperature_celsius integer,
    target_seconds bigint,
    peak_temperature_celsius float8,
    power_interrupted boolean default false not null,
    active boolean default false not null,
    constraint dryer_session_finish check (((ended_at is null) = (active or (not (reason is distinct from 'interrupted'::text))))),
    constraint dryer_sessions_check check ((ended_at > started_at)),
    constraint dryer_sessions_check1 check (((target_seconds is null) = (target_temperature_celsius is null))),
    constraint dryer_sessions_check2 check (((target_seconds is not null) or (detected_start is not null))),
    constraint dryer_sessions_check3 check (((not active) or ((target_seconds is not null) and (reason is null)))),
    constraint dryer_sessions_reason_check check ((reason = any (array['unassigned'::text, 'interrupted'::text]))),
    constraint dryer_sessions_target_seconds_check check (((target_seconds >= 1) and (target_seconds <= 604800))),
    constraint dryer_sessions_target_temperature_celsius_check check (((target_temperature_celsius >= 1) and (target_temperature_celsius <= 150))),
    constraint dryer_sessions_pkey primary key (id),
    constraint dryer_sessions_place_id_fkey foreign key (place_id) references places(id)
);

create index dryer_sessions_place on dryer_sessions (place_id, started_at desc);
create unique index one_assisted_session on dryer_sessions (place_id) where active;

create table assisted_visits (
    session_id uuid not null,
    spool_id uuid not null,
    arrived_at timestamptz not null,
    left_at timestamptz,
    constraint assisted_visits_session_id_fkey foreign key (session_id) references dryer_sessions(id) on delete cascade,
    constraint assisted_visits_spool_id_fkey foreign key (spool_id) references spools(id)
);

create index assisted_participants on assisted_visits (session_id, spool_id);
create unique index one_assisted_visit on assisted_visits (spool_id) where left_at is null;

create table assisted_temperatures (
    session_id uuid not null,
    observed_at timestamptz not null,
    celsius float8 not null,
    constraint assisted_temperatures_pkey primary key (session_id, observed_at),
    constraint assisted_temperatures_session_id_fkey foreign key (session_id) references dryer_sessions(id) on delete cascade
);

create index assisted_peaks on assisted_temperatures (session_id, celsius desc);

create table drying_entries (
    id uuid not null,
    place_id uuid,
    place_kind text default 'dryer'::text not null,
    started_at timestamptz not null,
    temperature_celsius integer,
    duration_seconds bigint,
    created_at timestamptz default now() not null,
    notes text,
    updated_at timestamptz default clock_timestamp() not null,
    ams_spot_id uuid,
    automatic_session_id uuid,
    automatic_end timestamptz,
    ams_unit_name text,
    ams_source uuid,
    ams_run uuid,
    ams_revision numeric(20, 0),
    ams_ended_at timestamptz,
    ams_uncertain_after timestamptz,
    ams_evidence jsonb,
    result_revision uuid default gen_random_uuid() not null,
    constraint drying_entries_ams_place check (((place_kind = 'ams'::text) = (ams_spot_id is not null))),
    constraint drying_entries_check check (((automatic_session_id is null) = (automatic_end is null))),
    constraint drying_entries_check1 check (((automatic_session_id is null) or ((ams_spot_id is null) and (temperature_celsius is null)))),
    constraint drying_entries_duration_positive check ((duration_seconds > 0)),
    constraint drying_entries_notes_not_blank check (((notes is null) or (length(btrim(notes)) > 0))),
    constraint drying_entries_place_kind_check check ((place_kind = any (array['dryer'::text, 'ams'::text]))),
    constraint drying_entries_temperature_positive check (((temperature_celsius is null) or (temperature_celsius > 0))),
    constraint drying_entries_typed_duration check (((ams_spot_id is not null) or (duration_seconds is not null))),
    constraint drying_entries_pkey primary key (id),
    constraint drying_entries_automatic_session_id_fkey foreign key (automatic_session_id) references dryer_sessions(id) on delete cascade,
    constraint drying_entries_place_is_dryer foreign key (place_id, place_kind) references places(id, kind)
);

create index automatic_entries on drying_entries (automatic_session_id) where automatic_session_id is not null;
create unique index drying_entries_ams_spot on drying_entries (ams_spot_id) where ams_spot_id is not null;
create index drying_entries_place on drying_entries (place_id, started_at);
create index drying_entries_place_id_idx on drying_entries (place_id);

create table drying_entry_spools (
    drying_entry_id uuid not null,
    spool_id uuid not null,
    constraint drying_entry_spools_pkey primary key (drying_entry_id, spool_id),
    constraint drying_entry_spools_drying_entry_id_fkey foreign key (drying_entry_id) references drying_entries(id) on delete cascade,
    constraint drying_entry_spools_spool_id_fkey foreign key (spool_id) references spools(id)
);

create index drying_entry_spools_spool on drying_entry_spools (spool_id);

-- Integration clients, reports and source address policy.

create table api_clients (
    id uuid not null,
    name text not null,
    scopes text[] not null,
    secret_hash bytea not null,
    created_at timestamptz default now() not null,
    last_token_at timestamptz,
    revoked_at timestamptz,
    last_request_at timestamptz,
    last_address inet,
    constraint api_clients_pkey primary key (id)
);

create unique index api_clients_name_in_use on api_clients (lower(name)) where revoked_at is null;

create table api_tokens (
    token_hash bytea not null,
    client_id uuid not null,
    scopes text[] not null,
    expires_at timestamptz not null,
    constraint api_tokens_pkey primary key (token_hash),
    constraint api_tokens_client_id_fkey foreign key (client_id) references api_clients(id)
);

create index api_tokens_expires_at on api_tokens (expires_at);

create table client_prints (
    id uuid not null,
    client_id uuid not null,
    print_ref text not null,
    spool_id uuid not null,
    name text,
    printer text,
    outcome text,
    grams numeric(12, 3) not null,
    taken numeric(12, 3) default 0 not null,
    created_at timestamptz default now() not null,
    updated_at timestamptz default now() not null,
    constraint client_prints_grams_check check ((grams >= (0)::numeric)),
    constraint client_prints_outcome_check check ((outcome = any (array['printing'::text, 'finished'::text, 'failed'::text, 'cancelled'::text]))),
    constraint client_prints_print_ref_check check (((length(print_ref) >= 1) and (length(print_ref) <= 128))),
    constraint client_prints_taken_check check ((taken >= (0)::numeric)),
    constraint client_prints_client_id_print_ref_spool_id_key unique (client_id, print_ref, spool_id),
    constraint client_prints_pkey primary key (id),
    constraint client_prints_client_id_fkey foreign key (client_id) references api_clients(id),
    constraint client_prints_spool_id_fkey foreign key (spool_id) references spools(id)
);

create index client_prints_spool on client_prints (spool_id);

create table client_usage_reports (
    client_id uuid not null,
    report_ref text not null,
    spool_id uuid not null,
    grams numeric(12, 3) not null,
    amount float8 not null,
    amount_unit text not null,
    print_ref text,
    created_at timestamptz default now() not null,
    constraint client_usage_reports_amount_unit_check check ((amount_unit = any (array['g'::text, 'mm'::text]))),
    constraint client_usage_reports_grams_check check ((grams > (0)::numeric)),
    constraint client_usage_reports_report_ref_check check (((length(report_ref) >= 1) and (length(report_ref) <= 128))),
    constraint client_usage_reports_pkey primary key (client_id, report_ref),
    constraint client_usage_reports_client_id_fkey foreign key (client_id) references api_clients(id),
    constraint client_usage_reports_spool_id_fkey foreign key (spool_id) references spools(id)
);

create table tailscale_connection (
    only_one boolean default true not null,
    client_id text,
    secret text not null,
    saved_at timestamptz default now() not null,
    tailnet text,
    read_at timestamptz,
    read_failure text,
    tried_at timestamptz,
    read_failure_code text,
    constraint tailscale_connection_only_one_check check (only_one),
    constraint tailscale_connection_secret_check check ((secret <> ''::text)),
    constraint tailscale_connection_pkey primary key (only_one)
);

create table tailnet_devices (
    id text not null,
    name text not null,
    os text default ''::text not null,
    addresses inet[] not null,
    online boolean default false not null,
    last_seen timestamptz,
    gone_since timestamptz,
    constraint tailnet_devices_name_check check (((char_length(name) >= 1) and (char_length(name) <= 80))),
    constraint tailnet_devices_pkey primary key (id)
);

create table spoolman_addresses (
    id uuid not null,
    network cidr not null,
    name text not null,
    created_at timestamptz default now() not null,
    last_request_at timestamptz,
    tailnet_device text,
    constraint spoolman_addresses_name_check check (((char_length(name) >= 1) and (char_length(name) <= 80))),
    constraint spoolman_addresses_no_overlap exclude using gist (network inet_ops with &&),
    constraint spoolman_addresses_pkey primary key (id),
    constraint spoolman_addresses_tailnet_device_fkey foreign key (tailnet_device) references tailnet_devices(id) on delete set null
);

create index spoolman_addresses_tailnet_device on spoolman_addresses (tailnet_device) where tailnet_device is not null;

create table trusted_proxies (
    id uuid not null,
    network cidr not null,
    name text not null,
    created_at timestamptz default now() not null,
    last_forwarded_at timestamptz,
    constraint trusted_proxies_name_check check (((char_length(name) >= 1) and (char_length(name) <= 80))),
    constraint trusted_proxies_no_overlap exclude using gist (network inet_ops with &&),
    constraint trusted_proxies_pkey primary key (id)
);

create table spoolman_filaments (
    number bigint generated always as identity,
    key jsonb not null,
    created_at timestamptz default now() not null,
    constraint spoolman_filaments_key_key unique (key),
    constraint spoolman_filaments_pkey primary key (number)
);

create table spoolman_vendors (
    number bigint generated always as identity,
    brand text not null,
    created_at timestamptz default now() not null,
    constraint spoolman_vendors_pkey primary key (number)
);

create unique index spoolman_vendors_brand on spoolman_vendors (lower(brand));

insert into filament_inventory_history default values;

-- Enabling a dryer and moving stock into it use the same membership rule.
create view dryer_contents as
    select d.place_id, s.id as spool_id
    from dryer_settings d join spools s using (place_id)
    where s.archived_at is null and not s.on_order;

create view dryer_energy as
    select o.place_id, o.source_id, o.revision, o.value, o.observed_at
    from place_sensor_observations o
    join place_climate_bindings c using (place_id, revision, source_id)
    where o.role = 'energy' and o.entity_id = c.energy and o.unit = 'kWh' and o.value >= 0;

-- The release holds the selected Host source before publishing bound readings.
-- Meter queries pass that same source ID rather than defining a second Host lookup.
create view dryer_meters as
    select place_id, source_id, revision, power, device_name
    from place_climate_bindings where power is not null;

create view dryer_temperatures as
    select place_id, revision, source_id, temperature
    from place_climate_bindings where temperature is not null;

create view filament_places as
    select id, code, kind, name, column_count, row_count, position, dehumidifier
    from places;

create function advance_filament_inventory() returns trigger
    language plpgsql
    as $$
begin
    if tg_op <> 'UPDATE' or old is distinct from new then
        update filament_inventory_history set revision = revision + 1;
    end if;
    return null;
end
$$;

create function announce_assisted_temperature() returns trigger
    language plpgsql
    as $$
begin
    perform notify_filament_change('places', changed_place_code(place_id))
        from dryer_sessions where id = new.session_id;
    return null;
end
$$;

-- Browser notifications are local to inventory and delivered only on commit.
create function notify_filament_change(kind text, id text) returns void
language sql as $$
    select pg_notify('filament_changes', kind || ':' || coalesce(id, ''));
$$;

create function announce_dried_with(was spools, now spools) returns void
    language sql
    as $$
    select notify_filament_change('drying', s.code)
        from drying_entry_spools mine
        join drying_entry_spools other on other.drying_entry_id = mine.drying_entry_id
        join spools s on s.id = other.spool_id
        where mine.spool_id = now.id and other.spool_id <> now.id
            and (was.details, was.details_edited) is distinct from (now.details, now.details_edited);
$$;

create function announce_filament_change(kind text, was text, now text) returns void
    language sql
    as $$
    select notify_filament_change(kind, id)
        from (select distinct id from unnest(array[was, now]) as id where id is not null) ids;
$$;

-- AFTER sees both measurements in the projection's multirow upsert. Keep null
-- power as an unavailable boundary even if a reconnect replaces the reading.
create function capture_dryer_sample() returns trigger
    language plpgsql
    as $$
begin
    insert into dryer_samples(place_id, at, meter, watts, energy_meter, kwh)
    select d.place_id, new.observed_at, b.revision,
           case when new.unit = 'W' and new.value >= 0 then new.value end,
           e.revision, e.value
    from dryer_settings d
    join dryer_meters b using (place_id)
    left join dryer_energy e on (e.place_id, e.source_id) = (d.place_id, b.source_id)
         and abs(extract(epoch from e.observed_at - new.observed_at)) < 1
    where d.place_id = new.place_id and new.observed_at >= d.enabled_at
      and (b.revision, b.source_id, b.power) = (new.revision, new.source_id, new.entity_id)
    for key share of d;
    return null;
end
$$;

create function changed_place_code(place uuid) returns text
    language sql stable
    as $$
    select code from places where id = place;
$$;

create function changed_spool_code(spool uuid) returns text
    language sql stable
    as $$
    select code from spools where id = spool;
$$;

create function drying_entry_changed() returns trigger
    language plpgsql
    as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform notify_filament_change('drying', s.code)
        from drying_entry_spools d join spools s on s.id = d.spool_id
        where d.drying_entry_id = coalesce(new.id, old.id);
    perform announce_filament_change(
        'places', changed_place_code(old.place_id), changed_place_code(new.place_id));
    return null;
end
$$;

create function drying_spool_changed() returns trigger
    language plpgsql
    as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change(
        'drying', changed_spool_code(old.spool_id), changed_spool_code(new.spool_id));
    return null;
end
$$;

create function forget_place_sensor_observations() returns trigger
    language plpgsql
    as $$
begin
    delete from place_sensor_observations
        where place_id = old.place_id and revision = old.revision;
    return null;
end
$$;

create function leave_assisted_dryer() returns trigger
    language plpgsql
    as $$
begin
    update assisted_visits v set left_at = clock_timestamp()
        from dryer_sessions d where d.id = v.session_id and v.spool_id = new.id
        and v.left_at is null and (new.place_id is distinct from d.place_id or new.archived_at is not null);
    return null;
end
$$;

create function measured_celsius(value float8, unit text) returns float8
    language sql immutable strict
    as $$
    select case unit
        when '°F' then (value - 32) / 1.8
        when 'K' then value - 273.15
        when '°C' then value end;
$$;

create function place_changed() returns trigger
    language plpgsql
    as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change('places', old.code, new.code);
    return null;
end
$$;

create function place_name(name text, label text, printer_name text) returns text
    language sql immutable
    as $$
    select coalesce(printer_name || ' ' || label, name)
$$;

create function place_part_changed() returns trigger
    language plpgsql
    as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change(
        'places', changed_place_code(old.place_id), changed_place_code(new.place_id));
    return null;
end
$$;

create function previous_peak(session uuid, at_time timestamptz) returns float8
    language sql stable
    as $$
    select max(celsius) from assisted_temperatures
    where session_id = session and observed_at <= at_time;
$$;

create function record_filament_placement() returns trigger
    language plpgsql
    as $$
declare
    changed_at timestamptz := clock_timestamp();
begin
    update filament_placement_visits set left_at = changed_at
        where spool_id = coalesce(new.id, old.id) and left_at is null;
    insert into filament_placement_visits (spool_id, place_id, position, entered_at)
        select id, place_id, position, changed_at
        from spools where id = new.id and place_id is not null
          and archived_at is null and removed_at is null and not on_order;
    return null;
end
$$;

create function refuse_retired_place_code() returns trigger
    language plpgsql
    as $$
begin
    if exists (select 1 from retired_place_codes where code = new.code) then
        raise exception 'place code % belonged to a deleted place', new.code
            using errcode = 'unique_violation';
    end if;
    return new;
end
$$;

create function refuse_retired_spool_code() returns trigger
    language plpgsql
    as $$
begin
    if exists (select 1 from retired_spool_codes where code = new.code) then
        raise exception 'spool code % belonged to a deleted spool', new.code
            using errcode = 'unique_violation';
    end if;
    return new;
end
$$;

create function retire_place_code() returns trigger
    language plpgsql
    as $$
begin
    insert into retired_place_codes (code) values (old.code) on conflict do nothing;
    return old;
end
$$;

create function retire_spool_code() returns trigger
    language plpgsql
    as $$
begin
    insert into retired_spool_codes (code) values (old.code) on conflict do nothing;
    return old;
end
$$;

create function return_to_assisted_dryer() returns trigger
    language plpgsql
    as $$
begin
    insert into assisted_visits(session_id, spool_id, arrived_at)
        select id, new.id, clock_timestamp() from dryer_sessions d
        where d.active and d.place_id = new.place_id
          and exists (select from assisted_visits where session_id = d.id and spool_id = new.id)
        for key share of d
        on conflict do nothing;
    return null;
end
$$;

create function reusable_spool_types_changed() returns trigger
    language plpgsql
    as $$
begin
    perform notify_filament_change('reusable', null);
    return null;
end
$$;

create function revise_filament_drying_result() returns trigger
    language plpgsql
    as $$
begin
    if old is distinct from new then
        new.result_revision := gen_random_uuid();
    end if;
    return new;
end
$$;

create function sample_assisted_temperature() returns trigger
    language plpgsql
    as $$
declare
    reading float8 := measured_celsius(new.value, new.unit);
begin
    insert into assisted_temperatures(session_id, observed_at, celsius)
        select d.id, new.observed_at, reading
        from dryer_sessions d join dryer_temperatures b using (place_id)
        where d.active and d.place_id = new.place_id and new.observed_at >= d.started_at
          and (b.revision, b.source_id, b.temperature) = (new.revision, new.source_id, new.entity_id)
          and reading > coalesce(previous_peak(d.id, new.observed_at), '-Infinity'::float8)
        for key share of d
        on conflict do nothing;
    return null;
end
$$;

create function spool_part_changed() returns trigger
    language plpgsql
    as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change(
        'spools', changed_spool_code(old.spool_id), changed_spool_code(new.spool_id));
    return null;
end
$$;

create function spools_changed() returns trigger
    language plpgsql
    as $$
begin
    if tg_op = 'UPDATE' and old is not distinct from new then
        return null;
    end if;
    perform announce_filament_change('spools', old.code, new.code);
    perform announce_dried_with(old, new);
    return null;
end
$$;

create function spot_text(name text, column_count integer, spot_column integer, spot_row integer) returns text
    language sql immutable
    as $$
    select case
        when spot_row is null then name
        when coalesce(column_count, 1) > 1 then
            name || ', column ' || spot_column || ', row ' || spot_row
        else name || ', row ' || spot_row
    end
$$;

create function spot_text(name text, column_count integer, spot_column integer, spot_row integer, ams_position integer) returns text
    language sql immutable
    as $$
    select case
        when ams_position is not null then name || ', position ' || ams_position
        else spot_text(name, column_count, spot_column, spot_row)
    end
$$;

create function spot_text(name text, column_count integer, row_count integer, spot_column integer, spot_row integer, ams_position integer) returns text
    language sql immutable
    as $$
    select case
        when column_count = 1 and row_count = 1 then name
        else spot_text(name, column_count, spot_column, spot_row, ams_position)
    end
$$;

create function track_dryer_visit() returns trigger
    language plpgsql
    as $$
declare
    moved_at timestamptz := clock_timestamp();
begin
    update dryer_visits set left_at = moved_at
        where (place_id, spool_id) = (old.place_id, new.id) and left_at is null;
    insert into dryer_visits(place_id, spool_id, arrived_at)
        select place_id, spool_id, moved_at from dryer_contents where spool_id = new.id;
    return null;
end
$$;

create function trusted_proxies_apart() returns trigger
    language plpgsql
    as $$
begin
    perform pg_advisory_xact_lock(hashtext('trusted_proxies and spoolman_addresses'));
    if tg_table_name = 'trusted_proxies' then
        if exists (select 1 from spoolman_addresses a where a.network && new.network) then
            raise exception 'a trusted proxy overlaps a Spoolman allowlist entry'
                using errcode = 'exclusion_violation', constraint = 'trusted_proxies_apart';
        end if;
    elsif exists (select 1 from trusted_proxies p where p.network && new.network) then
        raise exception 'a Spoolman allowlist entry overlaps a trusted proxy'
            using errcode = 'exclusion_violation', constraint = 'spoolman_addresses_apart';
    end if;
    return new;
end
$$;

create trigger assisted_departure after update of place_id, archived_at on spools
    for each row when (((old.place_id is distinct from new.place_id) or (old.archived_at is distinct from new.archived_at)))
    execute function leave_assisted_dryer();

create trigger assisted_return after update of place_id, archived_at on spools
    for each row when (((new.place_id is not null) and (new.archived_at is null)))
    execute function return_to_assisted_dryer();

create trigger assisted_temperature after insert or update on place_sensor_observations
    for each row when (new.role = 'temperature' and new.value is not null and new.unit in ('°C', '°F', 'K'))
    execute function sample_assisted_temperature();

create trigger assisted_temperature_changed after insert on assisted_temperatures
    for each row
    execute function announce_assisted_temperature();

create trigger capture_dryer_sample after insert or update on place_sensor_observations
    for each row when ((new.role = 'power'::text))
    execute function capture_dryer_sample();

create trigger client_prints_changed after insert or delete or update on client_prints
    for each row
    execute function spool_part_changed();

create trigger dryer_sessions_changed after insert or delete or update on dryer_sessions
    for each row
    execute function place_part_changed();

create trigger dryer_settings_changed after insert or delete or update of enabled_at on dryer_settings
    for each row
    execute function place_part_changed();

create trigger dryer_tracking_changed after update of detector on dryer_settings
    for each row when ((new.tracking or old.tracking))
    execute function place_part_changed();

create trigger drying_entries_changed after insert or delete or update on drying_entries
    for each row
    execute function drying_entry_changed();

create trigger drying_entry_spools_changed after insert or delete or update on drying_entry_spools
    for each row
    execute function drying_spool_changed();

create trigger filament_placement_visit after insert or delete on spools
    for each row
    execute function record_filament_placement();

create trigger filament_placement_visit_changed after update on spools
    for each row when (
        (old.place_id, old.position, old.archived_at, old.removed_at, old.on_order)
        is distinct from (new.place_id, new.position, new.archived_at, new.removed_at, new.on_order)
    )
    execute function record_filament_placement();

create trigger forget_place_sensor_observations after delete or update on place_climate_bindings
    for each row
    execute function forget_place_sensor_observations();

create trigger place_climate_bindings_changed after insert or delete or update on place_climate_bindings
    for each row
    execute function place_part_changed();

create constraint trigger place_inventory_revision after insert or delete or update on places deferrable initially deferred
    for each row
    execute function advance_filament_inventory();

create trigger places_changed after insert or delete or update on places
    for each row
    execute function place_changed();

create trigger places_refuse_retired_code before insert or update of code on places
    for each row
    execute function refuse_retired_place_code();

create trigger places_retire_code after delete on places
    for each row
    execute function retire_place_code();

create trigger reusable_spool_types_changed after insert or delete or update on reusable_spool_types for each statement
    execute function reusable_spool_types_changed();

create trigger revise_filament_drying_result before update on drying_entries
    for each row
    execute function revise_filament_drying_result();

create trigger spool_events_changed after insert or delete or update on spool_events
    for each row
    execute function spool_part_changed();

create constraint trigger spool_inventory_revision after insert or delete or update on spools deferrable initially deferred
    for each row
    execute function advance_filament_inventory();

create trigger spool_prints_changed after insert or delete or update on spool_prints
    for each row
    execute function spool_part_changed();

create trigger spool_tags_changed after insert or delete or update on spool_tags
    for each row
    execute function spool_part_changed();

create trigger spoolman_addresses_apart before insert or update of network on spoolman_addresses
    for each row
    execute function trusted_proxies_apart();

create trigger spools_changed after insert or delete or update on spools
    for each row
    execute function spools_changed();

create trigger spools_refuse_retired_code before insert or update of code on spools
    for each row
    execute function refuse_retired_spool_code();

create trigger spools_retire_code after delete on spools
    for each row
    execute function retire_spool_code();

create trigger start_dryer_visit after insert on spools
    for each row when ((new.place_id is not null))
    execute function track_dryer_visit();

create constraint trigger tag_inventory_revision after insert or delete or update on spool_tags deferrable initially deferred
    for each row
    execute function advance_filament_inventory();

create trigger track_dryer_visit after update of place_id, archived_at, on_order on spools
    for each row when (
        (old.place_id, old.archived_at, old.on_order)
        is distinct from (new.place_id, new.archived_at, new.on_order)
    )
    execute function track_dryer_visit();

create trigger trusted_proxies_apart before insert or update of network on trusted_proxies
    for each row
    execute function trusted_proxies_apart();
