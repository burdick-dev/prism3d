-- Machines' own material history. The tail row is locked until commit; a
-- rolled-back write cannot leave a hole or commit after a higher position.
create table machine_material_stream (
    singleton boolean primary key default true check (singleton),
    source uuid not null default gen_random_uuid(),
    generation uuid not null default gen_random_uuid(),
    tail bigint not null default 0,
    floor bigint not null default 0,
    check (floor >= 0 and tail >= floor)
);

insert into machine_material_stream default values;

create table machine_material_changes (
    position bigint primary key check (position > 0),
    record_version smallint not null default 1,
    first_seen_committed_at timestamptz,
    fact jsonb not null
);
create index machine_material_changes_unconfirmed
    on machine_material_changes (position) where first_seen_committed_at is null;

drop trigger if exists printer_positions_note_changed on printer_positions;
drop function if exists printer_position_note_changed();
drop trigger if exists printers_place_status_changed on printers;
drop function if exists printer_place_status_changed();

-- Retain equality tokens even across A → B → A. Display-only changes such as
-- percent or notes must not invalidate a person's placement review.
alter table printers add column placement_revision uuid not null default gen_random_uuid();
alter table printer_positions
    add column placement_revision uuid not null default gen_random_uuid(),
    add column topology_revision uuid not null default gen_random_uuid(),
    add column ambiguous_tag boolean not null default false,
    add column ambiguous_holder boolean not null default false,
    add column report_lost boolean not null default false,
    add column occupancy_at timestamptz,
    add column occupancy_recorded boolean not null default false;

create function advance_machine_placement_revision() returns trigger
language plpgsql as $$
begin
    if (old.connection_revision, old.model, old.protocol, old.address,
        old.status is null, old.status is not distinct from 'unavailable')
        is distinct from
       (new.connection_revision, new.model, new.protocol, new.address,
        new.status is null, new.status is not distinct from 'unavailable')
    then
        new.placement_revision := gen_random_uuid();
    end if;
    return new;
end
$$;

create trigger machines_placement_revision
    before update on printers
    for each row execute function advance_machine_placement_revision();

create function advance_slot_placement_revision() returns trigger
language plpgsql as $$
begin
    if (old.unit_id, old.unit_serial, old.attached, old.ambiguous_holder) is distinct from
       (new.unit_id, new.unit_serial, new.attached, new.ambiguous_holder) then
        new.topology_revision := gen_random_uuid();
    end if;
    if (old.unit_id, old.unit_serial, old.attached, old.loaded, old.unreported,
        old.material, old.color, old.brand, old.product, old.tag_kind, old.tag, old.ambiguous_tag,
        old.ambiguous_holder, old.report_lost, old.note is not distinct from 'may_be_on_external_holder')
        is distinct from
       (new.unit_id, new.unit_serial, new.attached, new.loaded, new.unreported,
        new.material, new.color, new.brand, new.product, new.tag_kind, new.tag, new.ambiguous_tag,
        new.ambiguous_holder, new.report_lost, new.note is not distinct from 'may_be_on_external_holder')
    then
        new.placement_revision := gen_random_uuid();
    end if;
    return new;
end
$$;

create trigger slots_placement_revision
    before update on printer_positions
    for each row execute function advance_slot_placement_revision();

alter table ams_drying_spots
    add column last_confirmed_at timestamptz,
    add column uncertain boolean not null default false,
    add column material_revision bigint not null default 0;
