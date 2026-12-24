-- Filament's private SQLite database. Enable foreign_keys and recursive_triggers
-- when opening each connection, before running migrations or owner queries.
-- UUIDs use SQLx's 16-byte BLOB representation. Timestamps are UTC TEXT with
-- six fractional digits, so ordinary comparisons and indexes use time order.
create temp table filament_empty_database (
    empty integer not null constraint filament_requires_empty_database check (empty = 1)
) strict;
insert into filament_empty_database
select not exists (
    select 1 from main.sqlite_schema
    where name not like 'sqlite\_%' escape '\' and name <> '_sqlx_migrations'
);
drop table filament_empty_database;

-- Permanent labels, stock and places.
create table retired_spool_codes (
    code text not null primary key
) strict;

create table retired_place_codes (
    code text not null primary key
) strict;

create table reusable_spool_types (
    id blob not null primary key check (length(id) = 16),
    name text not null,
    empty_weight_grams real not null,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    constraint reusable_spool_types_empty_weight_grams_check check (empty_weight_grams between 0 and 999999999.999),
    constraint reusable_spool_types_name_check check (length(trim(name)) > 0)
) strict;

create table places (
    id blob not null primary key check (length(id) = 16),
    kind text not null,
    name text not null,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    position integer not null default 0,
    printer_id blob check (length(printer_id) = 16),
    column_count integer,
    row_count integer,
    dehumidifier integer not null default 0 check (dehumidifier in (0, 1)),
    holder text,
    label text,
    unit_id integer,
    unit_serial text,
    unit_model text,
    position_count integer,
    code text not null,
    constraint places_ams check (
        (kind = 'ams') = (position_count is not null)
        and (kind = 'ams' or (unit_id is null and unit_serial is null and unit_model is null))
    ),
    constraint places_code_shape check (
        length(code) = 3 and code not glob '*[^A-HJKMNP-Z2-9]*' and instr(code, char(0)) = 0
    ),
    constraint places_column_count_check check (column_count > 0),
    constraint places_dehumidifier check (not dehumidifier or kind = 'cabinet'),
    constraint places_external check ((kind = 'external') = (holder is not null and label is not null)),
    constraint places_grid check ((kind in ('shelf', 'cabinet')) = (column_count is not null and row_count is not null)),
    constraint places_kind_check check (kind in ('shelf', 'cabinet', 'dryer', 'ams', 'external', 'used')),
    constraint places_name_check check (length(trim(name)) > 0),
    constraint places_position_count_check check (position_count > 0),
    constraint places_printer_kind check ((kind in ('ams', 'external')) = (printer_id is not null)),
    constraint places_row_count_check check (row_count > 0),
    constraint places_id_kind_key unique (id, kind)
) strict;

create unique index places_ams_serial on places (unit_serial) where kind = 'ams' and unit_serial is not null;
create unique index places_ams_unit on places (printer_id, unit_id) where kind = 'ams' and unit_serial is null;
create unique index places_code on places (code);
create unique index places_external_holder on places (printer_id, holder) where kind = 'external';

create table spools (
    id blob not null unique check (length(id) = 16),
    place_id blob references places(id),
    seller text,
    price real,
    currency text,
    remaining_weight_grams real not null,
    catalog_id blob check (length(catalog_id) = 16),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    number integer primary key autoincrement,
    starting_weight_grams real not null,
    bought_as text not null,
    own_spool_weight_grams real,
    reusable_spool_type_id blob references reusable_spool_types(id),
    bought_on text,
    lot text,
    notes text,
    archived_at text,
    archive_reason text,
    home_place_id blob references places(id),
    spot_column integer,
    spot_row integer,
    home_column integer,
    home_row integer,
    position integer,
    placed_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    details text,
    details_edited text not null default '{}',
    order_number text,
    code text not null,
    removed_at text,
    to_choose text,
    on_order integer not null default 0 check (on_order in (0, 1)),
    constraint spools_archive_reason check (
        (archived_at is null and archive_reason is null)
        or (archived_at is not null and (remaining_weight_grams = 0 or archive_reason is not null))
    ),
    constraint spools_archive_reason_not_blank check (length(trim(archive_reason)) > 0),
    constraint spools_bought_as check (bought_as in ('spool', 'cardboard', 'refill')),
    constraint spools_code_shape check (
        length(code) = 5 and code not glob '*[^A-HJKMNP-Z2-9]*' and code glob '*[A-Z]*'
            and instr(code, char(0)) = 0
    ),
    constraint spools_details_check check (json_type(details) = 'object'),
    constraint spools_details_edited_check check (json_type(details_edited) = 'object'),
    constraint spools_home_column_check check (home_column > 0),
    constraint spools_home_row_check check (home_row > 0),
    constraint spools_home_spot check ((home_column is null) = (home_row is null)),
    constraint spools_lot_check check (length(trim(lot)) > 0),
    constraint spools_notes_check check (length(trim(notes)) > 0),
    constraint spools_on_order_unplaced check (
        not on_order or (
            place_id is null and home_place_id is null and spot_column is null and spot_row is null
            and home_column is null and home_row is null and position is null and archived_at is null
        )
    ),
    constraint spools_one_holder check (own_spool_weight_grams is null or reusable_spool_type_id is null),
    constraint spools_order_number_check check (length(trim(order_number)) > 0),
    constraint spools_own_spool_weight_nonnegative check (own_spool_weight_grams between 0 and 999999999.999),
    constraint spools_position check (position is null or spot_row is null),
    constraint spools_position_check check (position > 0),
    constraint spools_price_currency check (
        (price is null and currency is null)
        or (price is not null and currency is not null and currency glob '[A-Z][A-Z][A-Z]' and instr(currency, char(0)) = 0)
    ),
    constraint spools_price_nonnegative check (price between 0 and 9999999999.99),
    constraint spools_refill_has_no_own_spool check (bought_as <> 'refill' or own_spool_weight_grams is null),
    constraint spools_remaining_weight_nonnegative check (remaining_weight_grams between 0 and 999999999.999),
    constraint spools_removed_used_up check (removed_at is null or archived_at is not null),
    constraint spools_seller_not_blank check (length(trim(seller)) > 0),
    constraint spools_spot check ((spot_column is null) = (spot_row is null)),
    constraint spools_spot_column_check check (spot_column > 0),
    constraint spools_spot_row_check check (spot_row > 0),
    constraint spools_starting_weight_nonnegative check (starting_weight_grams between 0 and 999999999.999),
    constraint spools_to_choose_alone check (to_choose is null or (catalog_id is null and details is null)),
    constraint spools_to_choose_check check (
        to_choose is null or coalesce(
            json_type(to_choose, '$.name') = 'text' and length(trim(to_choose ->> '$.name')) > 0,
            0
        )
    )
) strict;

create index spools_catalog_id_active on spools (catalog_id) where archived_at is null;
create unique index spools_code on spools (code);
create index spools_on_order on spools (number) where on_order;
create index spools_place_id_idx on spools (place_id);

create table spool_tags (
    id blob not null primary key check (length(id) = 16),
    spool_id blob not null references spools(id) on delete cascade,
    kind text not null,
    value text not null,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    released_at text,
    constraint spool_tags_kind_check check (kind in ('nfc', 'bambu_rfid')),
    constraint spool_tags_value_check check (length(trim(value)) > 0)
) strict;

create unique index spool_tags_linked_once on spool_tags (kind, value) where released_at is null;
create index spool_tags_spool on spool_tags (spool_id);

create table spool_events (
    id blob not null unique check (length(id) = 16),
    spool_id blob not null references spools(id) on delete cascade,
    kind text not null,
    detail text not null default '{}' check (json_valid(detail)),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    position integer primary key autoincrement,
    constraint spool_events_kind_check check (kind in (
        'added', 'edited', 'weighed', 'holder', 'used_up', 'archived', 'restored', 'moved',
        'tag_added', 'tag_removed', 'details_updated', 'linked', 'removed', 'unremoved',
        'took_over', 'usage_reported', 'received'
    ))
) strict;

create index spool_events_spool on spool_events (spool_id, position);

create table spool_imports (
    source text not null,
    source_id text not null,
    spool_id blob not null references spools(id) on delete cascade,
    imported_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    constraint spool_imports_source_check check (source in ('spoolman', 'filament_profiles')),
    constraint spool_imports_source_id_check check (length(trim(source_id)) > 0),
    primary key (source, source_id)
) strict;

create index spool_imports_spool on spool_imports (spool_id);

-- Machine references are local projections, never foreign keys into Machines.
create table filament_machine_display (
    id blob not null primary key check (length(id) = 16),
    name text not null,
    model text,
    status text,
    job_state text
) strict;

create table filament_slot_display (
    place_id blob not null references places(id) on delete cascade,
    printer_id blob not null references filament_machine_display(id) on delete cascade,
    holder text not null,
    unit_id integer,
    unit_serial text,
    position integer not null,
    seen_at text,
    loaded integer not null check (loaded in (0, 1)),
    tag_kind text,
    tag text,
    material text,
    brand text,
    product text,
    color text,
    remaining real,
    note text,
    constraint filament_slot_display_position_check check (position > 0),
    primary key (place_id, position)
) strict;

create table filament_job_display (
    id blob not null primary key check (length(id) = 16),
    name text,
    printer text,
    started_at text not null,
    ended_at text,
    state text not null,
    progress real
) strict;

create table filament_machines_checkpoints (
    feed text not null primary key,
    source blob not null check (length(source) = 16),
    generation blob not null check (length(generation) = 16),
    position integer not null,
    constraint filament_machines_checkpoints_feed_check check (feed in ('materials', 'usage')),
    constraint filament_machines_checkpoints_position_check check (position >= 0)
) strict;

-- Feed revisions are unsigned and cannot round-trip as SQLite INTEGER or REAL.
-- Compare canonical decimal strings by (length, revision) where ordering is needed.
create table filament_occupancy_evidence (
    source blob not null check (length(source) = 16),
    fact blob not null check (length(fact) = 16),
    revision text not null check (
        length(revision) between 1 and 20 and revision not glob '*[^0-9]*'
        and (length(revision) = 1 or substr(revision, 1, 1) <> '0')
    ),
    machine blob not null check (length(machine) = 16),
    holder text not null,
    serial text,
    position integer not null,
    observed_at text not null,
    state text not null,
    tag_kind text,
    tag text,
    place_id blob check (length(place_id) = 16),
    spool_id blob check (length(spool_id) = 16),
    unassigned text,
    constraint filament_occupancy_evidence_state_check check (state in ('detached', 'unreported', 'empty', 'loaded')),
    constraint filament_occupancy_evidence_unassigned_check check (unassigned in ('occupancy', 'ambiguous', 'spool')),
    primary key (source, fact)
) strict;

create index filament_occupancy_position on filament_occupancy_evidence (machine, holder, position, observed_at);
create index filament_occupancy_tag on filament_occupancy_evidence (tag_kind, tag, observed_at);

create table filament_placement_visits (
    id integer primary key autoincrement,
    spool_id blob not null check (length(spool_id) = 16),
    place_id blob not null check (length(place_id) = 16),
    position integer,
    entered_at text not null,
    left_at text
) strict;

create unique index filament_open_placement on filament_placement_visits (spool_id) where left_at is null;
create index filament_place_visits on filament_placement_visits (place_id, position, entered_at);

create table printer_reports_applied (
    place_id blob not null references places(id) on delete cascade,
    position integer not null,
    seen_at text not null,
    constraint printer_reports_applied_position_check check (position > 0),
    primary key (place_id, position)
) strict;

create table spool_prints (
    job_id blob not null check (length(job_id) = 16),
    holder text not null,
    position integer not null,
    spool_id blob references spools(id),
    grams real,
    taken real not null default 0,
    usage_at text,
    settled integer not null default 0 check (settled in (0, 1)),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    charged_net_grams real,
    usage_source blob check (length(usage_source) = 16),
    usage_fact blob check (length(usage_fact) = 16),
    usage_evidence text check (usage_evidence is null or json_valid(usage_evidence)),
    attribution_revision blob check (length(attribution_revision) = 16),
    attribution_gap text,
    constraint spool_prints_attribution_gap_check check (attribution_gap in ('occupancy', 'ambiguous', 'spool')),
    constraint spool_prints_charged_net_grams_check check (charged_net_grams > 0 and charged_net_grams <= 999999999.999),
    constraint spool_prints_grams_check check (grams between 0 and 999999999.999),
    constraint spool_prints_position_check check (position > 0),
    constraint spool_prints_taken_check check (taken between 0 and 999999999.999),
    primary key (job_id, holder, position),
    constraint spool_prints_usage_fact unique (usage_source, usage_fact)
) strict;

create index filament_usage_waiting_occupancy on spool_prints (holder, position, usage_at) where attribution_gap = 'occupancy';
create index spool_prints_spool on spool_prints (spool_id);

create table filament_usage_reconcile (
    usage_source blob not null,
    usage_fact blob not null,
    primary key (usage_source, usage_fact),
    foreign key (usage_source, usage_fact) references spool_prints(usage_source, usage_fact) on delete cascade
) strict;

create table filament_inventory_history (
    singleton integer not null primary key default 1 check (singleton = 1),
    source blob not null default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(source) = 16),
    generation blob not null default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(generation) = 16),
    revision text not null default '0',
    receipts_fenced integer not null default 0 check (receipts_fenced in (0, 1)),
    constraint filament_inventory_history_revision_check check (
        revision = cast(cast(revision as integer) as text) and cast(revision as integer) >= 0
    )
) strict;
insert into filament_inventory_history default values;

create table filament_ledger_receipts (
    operation blob not null primary key check (length(operation) = 16),
    principal blob not null check (length(principal) = 16),
    intent text not null check (json_valid(intent)),
    receipt text not null check (json_valid(receipt))
) strict;

-- Place bindings and current readings stay with the inventory they describe.
create table place_climate_bindings (
    place_id blob not null references places(id) on delete cascade,
    revision blob not null check (length(revision) = 16),
    device_id text not null,
    device_name text not null,
    source text not null,
    source_id blob not null check (length(source_id) = 16),
    humidity text,
    temperature text,
    power text,
    energy text,
    constraint place_climate_bindings_check check (
        humidity is not null or temperature is not null or power is not null or energy is not null
    ),
    primary key (place_id, device_id),
    unique (place_id, revision)
) strict;

create unique index place_energy on place_climate_bindings (place_id) where energy is not null;
create unique index place_humidity on place_climate_bindings (place_id) where humidity is not null;
create unique index place_power on place_climate_bindings (place_id) where power is not null;
create unique index place_temperature on place_climate_bindings (place_id) where temperature is not null;

create table place_sensor_observations (
    place_id blob not null references places(id) on delete cascade,
    revision blob not null check (length(revision) = 16),
    role text not null,
    entity_id text not null,
    source_id blob not null check (length(source_id) = 16),
    value real,
    unit text,
    observed_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    primary key (place_id, role)
) strict;

-- Drying history, detector inbox and assisted runs.
create table dryer_settings (
    place_id blob not null primary key references places(id) on delete cascade,
    enabled_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    start_watts real not null,
    standby_watts real not null,
    start_seconds integer not null,
    stop_seconds integer not null,
    detector text not null check (json_valid(detector)),
    tracking integer not null default 0 check (tracking in (0, 1)),
    constraint dryer_settings_check check (standby_watts >= 0 and start_watts > standby_watts and start_watts <= 100000),
    constraint dryer_settings_start_seconds_check check (start_seconds between 1 and 86400),
    constraint dryer_settings_stop_seconds_check check (stop_seconds between 1 and 86400)
) strict;

create table dryer_visits (
    place_id blob not null references dryer_settings(place_id) on delete cascade,
    spool_id blob not null references spools(id) on delete cascade,
    arrived_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    left_at text
) strict;

create unique index dryer_occupant on dryer_visits (place_id, spool_id) where left_at is null;

create table dryer_samples (
    seq integer primary key autoincrement,
    place_id blob not null references dryer_settings(place_id) on delete cascade,
    at text not null,
    meter blob not null check (length(meter) = 16),
    watts real,
    energy_meter blob check (length(energy_meter) = 16),
    kwh real
) strict;

create index dryer_samples_time on dryer_samples (place_id, at, seq);

create table dryer_sessions (
    id blob not null primary key check (length(id) = 16),
    place_id blob not null references places(id),
    meter_revision blob check (length(meter_revision) = 16),
    revision blob not null default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(revision) = 16),
    detected_start text,
    detected_end text,
    last_reading text,
    started_at text not null,
    ended_at text,
    peak_watts real,
    energy_kwh real,
    corrected integer not null default 0 check (corrected in (0, 1)),
    reason text,
    suggestions text not null default '[]' check (json_valid(suggestions)),
    target_temperature_celsius integer,
    target_seconds integer,
    peak_temperature_celsius real,
    power_interrupted integer not null default 0 check (power_interrupted in (0, 1)),
    active integer not null default 0 check (active in (0, 1)),
    constraint dryer_session_finish check ((ended_at is null) = (active or reason is 'interrupted')),
    constraint dryer_sessions_check check (ended_at > started_at),
    constraint dryer_sessions_check1 check ((target_seconds is null) = (target_temperature_celsius is null)),
    constraint dryer_sessions_check2 check (target_seconds is not null or detected_start is not null),
    constraint dryer_sessions_check3 check (not active or (target_seconds is not null and reason is null)),
    constraint dryer_sessions_reason_check check (reason in ('unassigned', 'interrupted')),
    constraint dryer_sessions_target_seconds_check check (target_seconds between 1 and 604800),
    constraint dryer_sessions_target_temperature_celsius_check check (target_temperature_celsius between 1 and 150)
) strict;

create index dryer_sessions_place on dryer_sessions (place_id, started_at desc);
create unique index one_assisted_session on dryer_sessions (place_id) where active;

create table assisted_visits (
    session_id blob not null references dryer_sessions(id) on delete cascade,
    spool_id blob not null references spools(id),
    arrived_at text not null,
    left_at text
) strict;

create index assisted_participants on assisted_visits (session_id, spool_id);
create unique index one_assisted_visit on assisted_visits (spool_id) where left_at is null;

create table assisted_temperatures (
    session_id blob not null references dryer_sessions(id) on delete cascade,
    observed_at text not null,
    celsius real not null,
    primary key (session_id, observed_at)
) strict;

create index assisted_peaks on assisted_temperatures (session_id, celsius desc);

create table drying_entries (
    id blob not null primary key check (length(id) = 16),
    place_id blob check (length(place_id) = 16),
    place_kind text not null default 'dryer',
    started_at text not null,
    temperature_celsius integer,
    duration_seconds integer,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    notes text,
    updated_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    ams_spot_id blob check (length(ams_spot_id) = 16),
    automatic_session_id blob references dryer_sessions(id) on delete cascade,
    automatic_end text,
    ams_unit_name text,
    ams_source blob check (length(ams_source) = 16),
    ams_run blob check (length(ams_run) = 16),
    ams_revision text check (
        length(ams_revision) between 1 and 20 and ams_revision not glob '*[^0-9]*'
        and (length(ams_revision) = 1 or substr(ams_revision, 1, 1) <> '0')
    ),
    ams_ended_at text,
    ams_uncertain_after text,
    ams_evidence text check (ams_evidence is null or json_valid(ams_evidence)),
    result_revision blob not null default (
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
    ) check (length(result_revision) = 16),
    constraint drying_entries_ams_place check ((place_kind = 'ams') = (ams_spot_id is not null)),
    constraint drying_entries_check check ((automatic_session_id is null) = (automatic_end is null)),
    constraint drying_entries_check1 check (automatic_session_id is null or (ams_spot_id is null and temperature_celsius is null)),
    constraint drying_entries_duration_positive check (duration_seconds > 0),
    constraint drying_entries_notes_not_blank check (length(trim(notes)) > 0),
    constraint drying_entries_place_kind_check check (place_kind in ('dryer', 'ams')),
    constraint drying_entries_temperature_positive check (temperature_celsius > 0),
    constraint drying_entries_typed_duration check (ams_spot_id is not null or duration_seconds is not null),
    constraint drying_entries_place_is_dryer foreign key (place_id, place_kind) references places(id, kind)
) strict;

create index automatic_entries on drying_entries (automatic_session_id) where automatic_session_id is not null;
create unique index drying_entries_ams_spot on drying_entries (ams_spot_id) where ams_spot_id is not null;
create index drying_entries_place on drying_entries (place_id, started_at);
create index drying_entries_place_id_idx on drying_entries (place_id);

create table drying_entry_spools (
    drying_entry_id blob not null references drying_entries(id) on delete cascade,
    spool_id blob not null references spools(id),
    primary key (drying_entry_id, spool_id)
) strict;

create index drying_entry_spools_spool on drying_entry_spools (spool_id);

-- Integration clients, reports and source address policy.
create table api_clients (
    id blob not null primary key check (length(id) = 16),
    name text not null,
    scopes text not null check (json_type(scopes) = 'array'),
    secret_hash blob not null,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    last_token_at text,
    revoked_at text,
    last_request_at text,
    last_address text
) strict;

create unique index api_clients_name_in_use on api_clients (lower(name)) where revoked_at is null;

create table api_tokens (
    token_hash blob not null primary key,
    client_id blob not null references api_clients(id),
    scopes text not null check (json_type(scopes) = 'array'),
    expires_at text not null
) strict;

create index api_tokens_expires_at on api_tokens (expires_at);

create table client_prints (
    id blob not null primary key check (length(id) = 16),
    client_id blob not null references api_clients(id),
    print_ref text not null,
    spool_id blob not null references spools(id),
    name text,
    printer text,
    outcome text,
    grams real not null,
    taken real not null default 0,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    updated_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    constraint client_prints_grams_check check (grams between 0 and 999999999.999),
    constraint client_prints_outcome_check check (outcome in ('printing', 'finished', 'failed', 'cancelled')),
    constraint client_prints_print_ref_check check (length(print_ref) between 1 and 128),
    constraint client_prints_taken_check check (taken between 0 and 999999999.999),
    unique (client_id, print_ref, spool_id)
) strict;

create index client_prints_spool on client_prints (spool_id);

create table client_usage_reports (
    client_id blob not null references api_clients(id),
    report_ref text not null,
    spool_id blob not null references spools(id),
    grams real not null,
    amount real not null,
    amount_unit text not null,
    print_ref text,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    constraint client_usage_reports_amount_unit_check check (amount_unit in ('g', 'mm')),
    constraint client_usage_reports_grams_check check (grams > 0 and grams <= 999999999.999),
    constraint client_usage_reports_report_ref_check check (length(report_ref) between 1 and 128),
    primary key (client_id, report_ref)
) strict;

create table tailscale_connection (
    only_one integer not null primary key default 1 check (only_one = 1),
    client_id text,
    secret text not null,
    saved_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    tailnet text,
    read_at text,
    read_failure text,
    tried_at text,
    read_failure_code text,
    constraint tailscale_connection_secret_check check (secret <> '')
) strict;

create table tailnet_devices (
    id text not null primary key,
    name text not null,
    os text not null default '',
    addresses text not null check (json_type(addresses) = 'array'),
    online integer not null default 0 check (online in (0, 1)),
    last_seen text,
    gone_since text,
    constraint tailnet_devices_name_check check (length(name) between 1 and 80)
) strict;

create table spoolman_addresses (
    id blob not null primary key check (length(id) = 16),
    network text not null,
    network_family integer not null check (network_family in (4, 6)),
    network_first blob not null,
    network_last blob not null,
    name text not null,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    last_request_at text,
    tailnet_device text references tailnet_devices(id) on delete set null,
    constraint spoolman_addresses_name_check check (length(name) between 1 and 80),
    check (length(network_first) = case network_family when 4 then 4 else 16 end),
    check (length(network_last) = length(network_first) and network_first <= network_last)
) strict;

create index spoolman_addresses_tailnet_device on spoolman_addresses (tailnet_device) where tailnet_device is not null;
create index spoolman_addresses_range on spoolman_addresses (network_family, network_first);

create table trusted_proxies (
    id blob not null primary key check (length(id) = 16),
    network text not null,
    network_family integer not null check (network_family in (4, 6)),
    network_first blob not null,
    network_last blob not null,
    name text not null,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'),
    last_forwarded_at text,
    constraint trusted_proxies_name_check check (length(name) between 1 and 80),
    check (length(network_first) = case network_family when 4 then 4 else 16 end),
    check (length(network_last) = length(network_first) and network_first <= network_last)
) strict;

create index trusted_proxies_range on trusted_proxies (network_family, network_first);

create table spoolman_filaments (
    number integer primary key autoincrement,
    key text not null unique check (json_valid(key)),
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z')
) strict;

create table spoolman_vendors (
    number integer primary key autoincrement,
    brand text not null,
    created_at text not null default (strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z')
) strict;

create unique index spoolman_vendors_brand on spoolman_vendors (lower(brand));

-- Pending browser invalidations are written and rolled back with the data.
create table filament_notices (
    notice text not null primary key
) strict;

-- SQLite has no callable SQL functions or defaults that can inspect other rows.
-- Use (select code from available_place_code) or available_spool_code as the
-- code expression of the INSERT so the candidate is picked inside the write.
-- Walk the short place namespace from a random start so even its last free
-- code can be allocated, and a full namespace cannot wedge a writer.
create view available_place_code as
    with recursive draws(n, attempts) as (
        values (abs(random() % 29791), 1)
        union all
        select (n + 1) % 29791, attempts + 1 from draws where attempts < 29791
    ), codes(code) as (
        select substr('ABCDEFGHJKMNPQRSTUVWXYZ23456789', 1 + n / 961, 1)
            || substr('ABCDEFGHJKMNPQRSTUVWXYZ23456789', 1 + (n / 31) % 31, 1)
            || substr('ABCDEFGHJKMNPQRSTUVWXYZ23456789', 1 + n % 31, 1)
        from draws
    )
    select code from codes
    where not exists (select 1 from places where places.code = codes.code)
        and not exists (select 1 from retired_place_codes where retired_place_codes.code = codes.code)
    limit 1;

create view available_spool_code as
    with recursive draws(characters, code) as (
        values (0, '')
        union all
        select characters + 1,
            (case when characters % 5 = 0 then '' else code end) ||
            substr('ABCDEFGHJKMNPQRSTUVWXYZ23456789', 1 + abs(random() % 31), 1)
        from draws where characters < 5 * 1024
    )
    select code from draws where characters > 0 and characters % 5 = 0
        and code glob '*[A-Z]*'
        and not exists (select 1 from spools where spools.code = draws.code)
        and not exists (select 1 from retired_spool_codes where retired_spool_codes.code = draws.code)
    limit 1;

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
create view dryer_meters as
    select place_id, source_id, revision, power, device_name
    from place_climate_bindings where power is not null;

create view dryer_temperatures as
    select place_id, revision, source_id, temperature
    from place_climate_bindings where temperature is not null;

create view filament_places as
    select id, code, kind, name, column_count, row_count, position, dehumidifier
    from places;

-- Deletion retires a label permanently; a normal UPDATE is not a deletion.
create trigger places_refuse_retired_code_insert before insert on places
when exists (select 1 from retired_place_codes where code = new.code)
begin
    select raise(abort, 'place code belonged to a deleted place');
end;

create trigger places_refuse_retired_code_update before update of code on places
when exists (select 1 from retired_place_codes where code = new.code)
begin
    select raise(abort, 'place code belonged to a deleted place');
end;

create trigger spools_refuse_retired_code_insert before insert on spools
when exists (select 1 from retired_spool_codes where code = new.code)
begin
    select raise(abort, 'spool code belonged to a deleted spool');
end;

create trigger spools_refuse_retired_code_update before update of code on spools
when exists (select 1 from retired_spool_codes where code = new.code)
begin
    select raise(abort, 'spool code belonged to a deleted spool');
end;

-- Stock revisions count actual row changes to places, spools and tags.
-- SQLite has no deferred constraint triggers. The count and notices remain
-- invisible to other connections until commit and roll back with the writes.
create trigger places_inserted after insert on places
begin
    update filament_inventory_history set revision = cast(revision as integer) + 1;
    insert or ignore into filament_notices values ('places:' || new.code) on conflict do nothing;
end;

create trigger places_deleted after delete on places
begin
    insert into retired_place_codes values (old.code) on conflict do nothing;
    update filament_inventory_history set revision = cast(revision as integer) + 1;
    insert or ignore into filament_notices values ('places:' || old.code) on conflict do nothing;
end;

create trigger places_updated after update on places
when (old.id, old.kind, old.name, old.created_at, old.position, old.printer_id,
      old.column_count, old.row_count, old.dehumidifier, old.holder, old.label, old.unit_id,
      old.unit_serial, old.unit_model, old.position_count, old.code)
  is not
     (new.id, new.kind, new.name, new.created_at, new.position, new.printer_id,
      new.column_count, new.row_count, new.dehumidifier, new.holder, new.label, new.unit_id,
      new.unit_serial, new.unit_model, new.position_count, new.code)
begin
    update filament_inventory_history set revision = cast(revision as integer) + 1;
    insert or ignore into filament_notices values ('places:' || old.code) on conflict do nothing;
    insert or ignore into filament_notices values ('places:' || new.code) on conflict do nothing;
end;

create trigger spools_inserted after insert on spools
begin
    update filament_inventory_history set revision = cast(revision as integer) + 1;
    insert or ignore into filament_notices values ('spools:' || new.code) on conflict do nothing;

    insert into filament_placement_visits (spool_id, place_id, position, entered_at)
        select new.id, new.place_id, new.position, strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'
        where new.place_id is not null and new.archived_at is null and new.removed_at is null and not new.on_order;
    insert into dryer_visits (place_id, spool_id)
        select place_id, spool_id from dryer_contents where spool_id = new.id;
end;

create trigger spools_deleted after delete on spools
begin
    insert into retired_spool_codes values (old.code) on conflict do nothing;
    update filament_inventory_history set revision = cast(revision as integer) + 1;
    insert or ignore into filament_notices values ('spools:' || old.code) on conflict do nothing;

    update filament_placement_visits set left_at = strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'
        where spool_id = old.id and left_at is null;
end;

create trigger spools_updated after update on spools
when (old.id, old.place_id, old.seller, old.price, old.currency, old.remaining_weight_grams,
      old.catalog_id, old.created_at, old.number, old.starting_weight_grams, old.bought_as,
      old.own_spool_weight_grams, old.reusable_spool_type_id, old.bought_on, old.lot, old.notes,
      old.archived_at, old.archive_reason, old.home_place_id, old.spot_column, old.spot_row,
      old.home_column, old.home_row, old.position, old.placed_at, json(old.details),
      json(old.details_edited), old.order_number, old.code, old.removed_at, json(old.to_choose), old.on_order)
  is not
     (new.id, new.place_id, new.seller, new.price, new.currency, new.remaining_weight_grams,
      new.catalog_id, new.created_at, new.number, new.starting_weight_grams, new.bought_as,
      new.own_spool_weight_grams, new.reusable_spool_type_id, new.bought_on, new.lot, new.notes,
      new.archived_at, new.archive_reason, new.home_place_id, new.spot_column, new.spot_row,
      new.home_column, new.home_row, new.position, new.placed_at, json(new.details),
      json(new.details_edited), new.order_number, new.code, new.removed_at, json(new.to_choose), new.on_order)
begin
    update filament_inventory_history set revision = cast(revision as integer) + 1;
    insert or ignore into filament_notices values ('spools:' || old.code) on conflict do nothing;
    insert or ignore into filament_notices values ('spools:' || new.code) on conflict do nothing;
    insert or ignore into filament_notices
        select 'drying:' || s.code from drying_entry_spools mine
        join drying_entry_spools other on other.drying_entry_id = mine.drying_entry_id
        join spools s on s.id = other.spool_id
        where mine.spool_id = new.id and other.spool_id <> new.id
            and (json(old.details), json(old.details_edited)) is not (json(new.details), json(new.details_edited))
        on conflict do nothing;
end;

create trigger spool_tags_inserted after insert on spool_tags
begin
    update filament_inventory_history set revision = cast(revision as integer) + 1;
    insert or ignore into filament_notices select 'spools:' || code from spools where id = new.spool_id
        on conflict do nothing;
end;

create trigger spool_tags_deleted after delete on spool_tags
begin
    update filament_inventory_history set revision = cast(revision as integer) + 1;
    insert or ignore into filament_notices select 'spools:' || code from spools where id = old.spool_id
        on conflict do nothing;
end;

create trigger spool_tags_updated after update on spool_tags
when (old.id, old.spool_id, old.kind, old.value, old.created_at, old.released_at)
  is not (new.id, new.spool_id, new.kind, new.value, new.created_at, new.released_at)
begin
    update filament_inventory_history set revision = cast(revision as integer) + 1;
    insert or ignore into filament_notices select 'spools:' || code from spools where id in (old.spool_id, new.spool_id)
        on conflict do nothing;
end;

create trigger spool_placement_changed after update of place_id, position, archived_at, removed_at, on_order on spools
when (old.place_id, old.position, old.archived_at, old.removed_at, old.on_order)
  is not (new.place_id, new.position, new.archived_at, new.removed_at, new.on_order)
begin
    update filament_placement_visits set left_at = strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'
        where spool_id = new.id and left_at is null;
    insert into filament_placement_visits (spool_id, place_id, position, entered_at)
        select new.id, new.place_id, new.position, strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'
        where new.place_id is not null and new.archived_at is null and new.removed_at is null and not new.on_order;
end;

create trigger track_dryer_visit after update of place_id, archived_at, on_order on spools
when (old.place_id, old.archived_at, old.on_order) is not (new.place_id, new.archived_at, new.on_order)
begin
    update dryer_visits set left_at = strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'
        where (place_id, spool_id) = (old.place_id, new.id) and left_at is null;
    insert into dryer_visits (place_id, spool_id)
        select place_id, spool_id from dryer_contents where spool_id = new.id;
end;

-- Close an old assisted visit before reopening a visit to an active session.
-- A spool qualifies for return only if it already participated in that run.
create trigger track_assisted_visit after update of place_id, archived_at on spools
begin
    update assisted_visits set left_at = strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'
        where spool_id = new.id and left_at is null
          and (old.place_id, old.archived_at) is not (new.place_id, new.archived_at)
          and exists (
              select 1 from dryer_sessions d where d.id = assisted_visits.session_id
                and (new.place_id is not d.place_id or new.archived_at is not null)
          );
    insert into assisted_visits (session_id, spool_id, arrived_at)
        select d.id, new.id, strftime('%Y-%m-%dT%H:%M:%f','now')||'000Z'
        from dryer_sessions d
        where d.active and d.place_id = new.place_id and new.archived_at is null
          and exists (select 1 from assisted_visits where session_id = d.id and spool_id = new.id)
        on conflict do nothing;
end;

-- As SQLite executes AFTER triggers per row, projection writes the energy
-- observations before the power observations of a batch. Keep null power as
-- an unavailable boundary, even when a reconnect replaces a reading.
create view dryer_power_samples as
    select d.place_id, p.observed_at as at, b.revision as meter,
           case when p.unit = 'W' and p.value >= 0 then p.value end as watts,
           e.revision as energy_meter, e.value as kwh
    from dryer_settings d
    join dryer_meters b using (place_id)
    join place_sensor_observations p
        on (p.place_id, p.revision, p.source_id, p.entity_id) = (d.place_id, b.revision, b.source_id, b.power)
    left join dryer_energy e on (e.place_id, e.source_id) = (d.place_id, b.source_id)
        -- Shift the whole seconds only; preserve the six fractional digits
        -- so a pair exactly one second apart is not treated as simultaneous.
        and e.observed_at > (strftime('%Y-%m-%dT%H:%M:%S', substr(p.observed_at, 1, 19), '-1 second') || substr(p.observed_at, 20))
        and e.observed_at < (strftime('%Y-%m-%dT%H:%M:%S', substr(p.observed_at, 1, 19), '+1 second') || substr(p.observed_at, 20))
    where p.role = 'power' and p.observed_at >= d.enabled_at;

create trigger capture_dryer_sample_insert after insert on place_sensor_observations
when new.role = 'power'
begin
    insert into dryer_samples (place_id, at, meter, watts, energy_meter, kwh)
        select place_id, at, meter, watts, energy_meter, kwh from dryer_power_samples where place_id = new.place_id;
end;

create trigger capture_dryer_sample_update after update on place_sensor_observations
when new.role = 'power'
begin
    insert into dryer_samples (place_id, at, meter, watts, energy_meter, kwh)
        select place_id, at, meter, watts, energy_meter, kwh from dryer_power_samples where place_id = new.place_id;
end;

create view assisted_temperature_readings as
    select d.id as session_id, d.place_id, o.observed_at,
        case o.unit when '°F' then (o.value - 32) / 1.8
                    when 'K' then o.value - 273.15
                    when '°C' then o.value end as celsius
    from dryer_sessions d join dryer_temperatures b using (place_id)
    join place_sensor_observations o
        on (o.place_id, o.revision, o.source_id, o.entity_id) = (d.place_id, b.revision, b.source_id, b.temperature)
    where o.role = 'temperature' and d.active and o.observed_at >= d.started_at;

create trigger sample_assisted_temperature_insert after insert on place_sensor_observations
when new.role = 'temperature' and new.value is not null and new.unit in ('°C', '°F', 'K')
begin
    insert into assisted_temperatures (session_id, observed_at, celsius)
        select session_id, observed_at, celsius from assisted_temperature_readings r
        where place_id = new.place_id and not exists (
            select 1 from assisted_temperatures t where t.session_id = r.session_id
                and t.observed_at <= r.observed_at and t.celsius >= r.celsius
        )
        on conflict do nothing;
end;

create trigger sample_assisted_temperature_update after update on place_sensor_observations
when new.role = 'temperature' and new.value is not null and new.unit in ('°C', '°F', 'K')
begin
    insert into assisted_temperatures (session_id, observed_at, celsius)
        select session_id, observed_at, celsius from assisted_temperature_readings r
        where place_id = new.place_id and not exists (
            select 1 from assisted_temperatures t where t.session_id = r.session_id
                and t.observed_at <= r.observed_at and t.celsius >= r.celsius
        )
        on conflict do nothing;
end;

create trigger assisted_temperature_changed after insert on assisted_temperatures
begin
    insert or ignore into filament_notices
        select 'places:' || coalesce(
            (select p.code from places p where p.id = d.place_id), ''
        ) from dryer_sessions d where d.id = new.session_id
        on conflict do nothing;
end;

create trigger place_climate_bindings_inserted after insert on place_climate_bindings
begin
    insert or ignore into filament_notices select 'places:' || code from places where id = new.place_id
        on conflict do nothing;
end;

create trigger place_climate_bindings_deleted after delete on place_climate_bindings
begin
    delete from place_sensor_observations where place_id = old.place_id and revision = old.revision;
    insert or ignore into filament_notices select 'places:' || code from places where id = old.place_id
        on conflict do nothing;
end;

create trigger forget_changed_place_sensor_observations after update on place_climate_bindings
begin
    delete from place_sensor_observations where place_id = old.place_id and revision = old.revision;
end;

create trigger place_climate_bindings_updated after update on place_climate_bindings
when (old.place_id, old.revision, old.device_id, old.device_name, old.source, old.source_id,
      old.humidity, old.temperature, old.power, old.energy)
  is not
     (new.place_id, new.revision, new.device_id, new.device_name, new.source, new.source_id,
      new.humidity, new.temperature, new.power, new.energy)
begin
    insert or ignore into filament_notices select 'places:' || code from places where id in (old.place_id, new.place_id)
        on conflict do nothing;
end;

create trigger dryer_sessions_inserted after insert on dryer_sessions
begin
    insert or ignore into filament_notices select 'places:' || code from places where id = new.place_id
        on conflict do nothing;
end;

create trigger dryer_sessions_deleted after delete on dryer_sessions
begin
    insert or ignore into filament_notices select 'places:' || code from places where id = old.place_id
        on conflict do nothing;
end;

create trigger dryer_sessions_updated after update on dryer_sessions
when (old.id, old.place_id, old.meter_revision, old.revision, old.detected_start, old.detected_end,
      old.last_reading, old.started_at, old.ended_at, old.peak_watts, old.energy_kwh, old.corrected,
      old.reason, json(old.suggestions), old.target_temperature_celsius, old.target_seconds,
      old.peak_temperature_celsius, old.power_interrupted, old.active)
  is not
     (new.id, new.place_id, new.meter_revision, new.revision, new.detected_start, new.detected_end,
      new.last_reading, new.started_at, new.ended_at, new.peak_watts, new.energy_kwh, new.corrected,
      new.reason, json(new.suggestions), new.target_temperature_celsius, new.target_seconds,
      new.peak_temperature_celsius, new.power_interrupted, new.active)
begin
    insert or ignore into filament_notices select 'places:' || code from places where id in (old.place_id, new.place_id)
        on conflict do nothing;
end;

create trigger dryer_settings_inserted after insert on dryer_settings
begin
    insert or ignore into filament_notices select 'places:' || code from places where id = new.place_id
        on conflict do nothing;
end;

create trigger dryer_settings_deleted after delete on dryer_settings
begin
    insert or ignore into filament_notices select 'places:' || code from places where id = old.place_id
        on conflict do nothing;
end;

create trigger dryer_settings_reconfigured after update of enabled_at on dryer_settings
when (old.place_id, old.enabled_at, old.start_watts, old.standby_watts, old.start_seconds,
      old.stop_seconds, json(old.detector), old.tracking)
  is not
     (new.place_id, new.enabled_at, new.start_watts, new.standby_watts, new.start_seconds,
      new.stop_seconds, json(new.detector), new.tracking)
begin
    insert or ignore into filament_notices select 'places:' || code from places where id in (old.place_id, new.place_id)
        on conflict do nothing;
end;

create trigger dryer_tracking_changed after update of detector on dryer_settings
when (new.tracking or old.tracking)
  and (old.place_id, old.enabled_at, old.start_watts, old.standby_watts, old.start_seconds,
       old.stop_seconds, json(old.detector), old.tracking)
   is not
      (new.place_id, new.enabled_at, new.start_watts, new.standby_watts, new.start_seconds,
       new.stop_seconds, json(new.detector), new.tracking)
begin
    insert or ignore into filament_notices select 'places:' || code from places where id in (old.place_id, new.place_id)
        on conflict do nothing;
end;

create trigger drying_entries_inserted after insert on drying_entries
begin
    insert or ignore into filament_notices select 'places:' || code from places where id = new.place_id
        on conflict do nothing;
end;

create trigger drying_entries_deleted after delete on drying_entries
begin
    -- The drying_entry_spools cascade sends spool notices before this trigger.
    insert or ignore into filament_notices select 'places:' || code from places where id = old.place_id
        on conflict do nothing;
end;

-- Ignore the trigger's own update of result_revision. SQLite RETURNING sees
-- the row before AFTER triggers; a reader of the revision must read it back.
create trigger drying_entries_updated after update on drying_entries
when (old.id, old.place_id, old.place_kind, old.started_at, old.temperature_celsius, old.duration_seconds,
      old.created_at, old.notes, old.updated_at, old.ams_spot_id, old.automatic_session_id, old.automatic_end,
      old.ams_unit_name, old.ams_source, old.ams_run, old.ams_revision,
      old.ams_ended_at, old.ams_uncertain_after, json(old.ams_evidence))
  is not
     (new.id, new.place_id, new.place_kind, new.started_at, new.temperature_celsius, new.duration_seconds,
      new.created_at, new.notes, new.updated_at, new.ams_spot_id, new.automatic_session_id, new.automatic_end,
      new.ams_unit_name, new.ams_source, new.ams_run, new.ams_revision,
      new.ams_ended_at, new.ams_uncertain_after, json(new.ams_evidence))
begin
    update drying_entries set result_revision =
        unhex(hex(randomblob(6)) || '4' || substr(hex(randomblob(2)), 2)
            || substr('89AB', 1 + abs(random() % 4), 1) || substr(hex(randomblob(8)), 2))
        where id = new.id;
    insert or ignore into filament_notices
        select 'drying:' || s.code from drying_entry_spools d join spools s on s.id = d.spool_id
        where d.drying_entry_id = new.id
        on conflict do nothing;
    insert or ignore into filament_notices select 'places:' || code from places where id in (old.place_id, new.place_id)
        on conflict do nothing;
end;

create trigger drying_entry_spools_inserted after insert on drying_entry_spools
begin
    insert or ignore into filament_notices select 'drying:' || code from spools where id = new.spool_id
        on conflict do nothing;
end;

create trigger drying_entry_spools_deleted after delete on drying_entry_spools
begin
    insert or ignore into filament_notices select 'drying:' || code from spools where id = old.spool_id
        on conflict do nothing;
end;

create trigger drying_entry_spools_updated after update on drying_entry_spools
when (old.drying_entry_id, old.spool_id) is not (new.drying_entry_id, new.spool_id)
begin
    insert or ignore into filament_notices select 'drying:' || code from spools where id in (old.spool_id, new.spool_id)
        on conflict do nothing;
end;

create trigger spool_events_inserted after insert on spool_events
begin
    insert or ignore into filament_notices select 'spools:' || code from spools where id = new.spool_id
        on conflict do nothing;
end;

create trigger spool_events_deleted after delete on spool_events
begin
    insert or ignore into filament_notices select 'spools:' || code from spools where id = old.spool_id
        on conflict do nothing;
end;

create trigger spool_events_updated after update on spool_events
when (old.id, old.spool_id, old.kind, json(old.detail), old.created_at, old.position)
  is not (new.id, new.spool_id, new.kind, json(new.detail), new.created_at, new.position)
begin
    insert or ignore into filament_notices select 'spools:' || code from spools where id in (old.spool_id, new.spool_id)
        on conflict do nothing;
end;

create trigger spool_prints_inserted after insert on spool_prints
begin
    insert or ignore into filament_notices select 'spools:' || code from spools where id = new.spool_id
        on conflict do nothing;
end;

create trigger spool_prints_deleted after delete on spool_prints
begin
    insert or ignore into filament_notices select 'spools:' || code from spools where id = old.spool_id
        on conflict do nothing;
end;

create trigger spool_prints_updated after update on spool_prints
when (old.job_id, old.holder, old.position, old.spool_id, old.grams, old.taken, old.usage_at, old.settled,
      old.created_at, old.charged_net_grams, old.usage_source, old.usage_fact, json(old.usage_evidence),
      old.attribution_revision, old.attribution_gap)
  is not
     (new.job_id, new.holder, new.position, new.spool_id, new.grams, new.taken, new.usage_at, new.settled,
      new.created_at, new.charged_net_grams, new.usage_source, new.usage_fact, json(new.usage_evidence),
      new.attribution_revision, new.attribution_gap)
begin
    insert or ignore into filament_notices select 'spools:' || code from spools where id in (old.spool_id, new.spool_id)
        on conflict do nothing;
end;

create trigger client_prints_inserted after insert on client_prints
begin
    insert or ignore into filament_notices select 'spools:' || code from spools where id = new.spool_id
        on conflict do nothing;
end;

create trigger client_prints_deleted after delete on client_prints
begin
    insert or ignore into filament_notices select 'spools:' || code from spools where id = old.spool_id
        on conflict do nothing;
end;

create trigger client_prints_updated after update on client_prints
when (old.id, old.client_id, old.print_ref, old.spool_id, old.name, old.printer, old.outcome,
      old.grams, old.taken, old.created_at, old.updated_at)
  is not
     (new.id, new.client_id, new.print_ref, new.spool_id, new.name, new.printer, new.outcome,
      new.grams, new.taken, new.created_at, new.updated_at)
begin
    insert or ignore into filament_notices select 'spools:' || code from spools where id in (old.spool_id, new.spool_id)
        on conflict do nothing;
end;

-- PostgreSQL announces reusable tools per statement; SQLite coalesces matching
-- rows into a single pending notice. A statement that hits no rows has no trigger.
create trigger reusable_spool_types_inserted after insert on reusable_spool_types
begin
    insert or ignore into filament_notices values ('reusable:') on conflict do nothing;
end;

create trigger reusable_spool_types_deleted after delete on reusable_spool_types
begin
    insert or ignore into filament_notices values ('reusable:') on conflict do nothing;
end;

create trigger reusable_spool_types_updated after update on reusable_spool_types
begin
    insert or ignore into filament_notices values ('reusable:') on conflict do nothing;
end;

-- Big-endian inclusive bounds are comparable within one family. SQLite's
-- serialized writers make these checks atomic with the insert or edit.
-- Check the other list before the same list, like the PostgreSQL trigger.
create trigger spoolman_addresses_exclude_insert before insert on spoolman_addresses
begin
    select case
        when exists (select 1 from trusted_proxies a where a.network_family = new.network_family
            and a.network_first <= new.network_last and new.network_first <= a.network_last)
            then raise(abort, 'spoolman_addresses_apart')
        when exists (select 1 from spoolman_addresses a where a.network_family = new.network_family
            and a.network_first <= new.network_last and new.network_first <= a.network_last)
            then raise(abort, 'spoolman_addresses_no_overlap')
    end;
end;

create trigger spoolman_addresses_exclude_update before update of
    network, network_family, network_first, network_last on spoolman_addresses
begin
    select case
        when exists (select 1 from trusted_proxies a where a.network_family = new.network_family
            and a.network_first <= new.network_last and new.network_first <= a.network_last)
            then raise(abort, 'spoolman_addresses_apart')
        when exists (select 1 from spoolman_addresses a where a.network_family = new.network_family
            and a.network_first <= new.network_last and new.network_first <= a.network_last and a.id <> old.id)
            then raise(abort, 'spoolman_addresses_no_overlap')
    end;
end;

create trigger trusted_proxies_exclude_insert before insert on trusted_proxies
begin
    select case
        when exists (select 1 from spoolman_addresses a where a.network_family = new.network_family
            and a.network_first <= new.network_last and new.network_first <= a.network_last)
            then raise(abort, 'trusted_proxies_apart')
        when exists (select 1 from trusted_proxies a where a.network_family = new.network_family
            and a.network_first <= new.network_last and new.network_first <= a.network_last)
            then raise(abort, 'trusted_proxies_no_overlap')
    end;
end;

create trigger trusted_proxies_exclude_update before update of
    network, network_family, network_first, network_last on trusted_proxies
begin
    select case
        when exists (select 1 from spoolman_addresses a where a.network_family = new.network_family
            and a.network_first <= new.network_last and new.network_first <= a.network_last)
            then raise(abort, 'trusted_proxies_apart')
        when exists (select 1 from trusted_proxies a where a.network_family = new.network_family
            and a.network_first <= new.network_last and new.network_first <= a.network_last and a.id <> old.id)
            then raise(abort, 'trusted_proxies_no_overlap')
    end;
end;
