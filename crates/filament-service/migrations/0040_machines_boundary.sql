-- Local display projections and durable receiver state. No foreign owner relation is needed.
create table filament_machine_display (
    id uuid primary key,
    name text not null,
    model text,
    status text,
    job_state text
);

create table filament_slot_display (
    place_id uuid not null references places (id) on delete cascade,
    printer_id uuid not null references filament_machine_display (id) on delete cascade,
    holder text not null,
    unit_id integer,
    unit_serial text,
    position integer not null check (position > 0),
    seen_at timestamptz,
    loaded boolean not null,
    tag_kind text,
    tag text,
    material text,
    brand text,
    product text,
    color text,
    remaining double precision,
    note text,
    primary key (place_id, position)
);

create table filament_machines_checkpoints (
    feed text primary key check (feed in ('materials', 'usage')),
    source uuid not null,
    generation uuid not null,
    position bigint not null check (position >= 0)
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
    state text not null check (state in ('detached', 'unreported', 'empty', 'loaded')),
    tag_kind text,
    tag text,
    place_id uuid,
    spool_id uuid,
    unassigned text check (unassigned in ('occupancy', 'ambiguous', 'spool')),
    primary key (source, fact)
);
create index filament_occupancy_position on filament_occupancy_evidence
    (machine, holder, position, observed_at);
create index filament_occupancy_tag on filament_occupancy_evidence (tag_kind, tag, observed_at);

-- The local visit record proves a placement at observation time, even if it moved before replay.
-- The legacy snapshot supplies no evidence about earlier times; begin coverage at migration.
create table filament_placement_visits (
    id bigint generated always as identity primary key,
    spool_id uuid not null,
    place_id uuid not null,
    position integer,
    entered_at timestamptz not null,
    left_at timestamptz
);
create unique index filament_open_placement on filament_placement_visits (spool_id) where left_at is null;
create index filament_place_visits on filament_placement_visits (place_id, position, entered_at);

insert into filament_placement_visits (spool_id, place_id, position, entered_at)
    select id, place_id, position, statement_timestamp() from spools
    where place_id is not null and archived_at is null and removed_at is null and not on_order;

create function record_filament_placement() returns trigger language plpgsql as $$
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

create trigger filament_placement_visit after insert or delete on spools
    for each row execute function record_filament_placement();
create trigger filament_placement_visit_changed after update on spools
    for each row when (
        (old.place_id, old.position, old.archived_at, old.removed_at, old.on_order) is distinct from
        (new.place_id, new.position, new.archived_at, new.removed_at, new.on_order))
    execute function record_filament_placement();

alter table spool_prints
    add column usage_source uuid,
    add column usage_fact uuid,
    add column usage_evidence jsonb,
    add column attribution_revision uuid,
    add column attribution_gap text check (attribution_gap in ('occupancy', 'ambiguous', 'spool')),
    add constraint spool_prints_usage_fact unique (usage_source, usage_fact);
create index filament_usage_waiting_occupancy
    on spool_prints (holder, position, usage_at) where attribution_gap = 'occupancy';

create table filament_usage_reconcile (
    usage_source uuid not null,
    usage_fact uuid not null,
    primary key (usage_source, usage_fact),
    foreign key (usage_source, usage_fact) references spool_prints (usage_source, usage_fact) on delete cascade
);

create table filament_job_display (
    id uuid primary key,
    name text,
    printer text,
    started_at timestamptz not null,
    ended_at timestamptz,
    state text not null,
    progress double precision
);

alter table drying_entries
    add column ams_unit_name text,
    add column ams_source uuid,
    add column ams_run uuid,
    add column ams_revision numeric(20, 0),
    add column ams_ended_at timestamptz,
    add column ams_uncertain_after timestamptz,
    add column ams_evidence jsonb,
    add column result_revision uuid not null default gen_random_uuid();

create function revise_filament_drying_result() returns trigger language plpgsql as $$
begin
    if old is distinct from new then
        new.result_revision := gen_random_uuid();
    end if;
    return new;
end
$$;
create trigger revise_filament_drying_result before update on drying_entries
    for each row execute function revise_filament_drying_result();

-- Owner-local, coalesced invalidation. The revision is a committed state
-- watermark, not a journal position or permission to act on equipment.
create table filament_inventory_history (
    singleton boolean primary key default true check (singleton),
    source uuid not null default gen_random_uuid(),
    generation uuid not null default gen_random_uuid(),
    revision bigint not null default 0 check (revision >= 0),
    receipts_fenced boolean not null default false
);
insert into filament_inventory_history default values;

create function advance_filament_inventory() returns trigger language plpgsql as $$
begin
    if tg_op <> 'UPDATE' or old is distinct from new then
        update filament_inventory_history set revision = revision + 1;
    end if;
    return null;
end
$$;
create constraint trigger spool_inventory_revision after insert or update or delete on spools
    deferrable initially deferred for each row execute function advance_filament_inventory();
create constraint trigger tag_inventory_revision after insert or update or delete on spool_tags
    deferrable initially deferred for each row execute function advance_filament_inventory();
create constraint trigger place_inventory_revision after insert or update or delete on places
    deferrable initially deferred for each row execute function advance_filament_inventory();

create table filament_ledger_receipts (
    operation uuid primary key,
    principal uuid not null,
    intent jsonb not null,
    receipt jsonb not null
);
