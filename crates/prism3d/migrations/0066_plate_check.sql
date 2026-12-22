-- Advisory calibration is independent of plate_cleared and production bed reviews.
alter table printers
    add column plate_check_revision uuid not null default gen_random_uuid(),
    add column plate_check_area jsonb;

create table plate_references (
    id uuid primary key default gen_random_uuid(),
    printer_id uuid not null references printers(id) on delete cascade,
    name text not null check (length(name) between 1 and 40),
    image bytea not null check (octet_length(image) between 1 and 1048576)
);
create index plate_references_printer on plate_references(printer_id);

-- Never compare another camera's view, even if its proportions are identical.
create function reset_plate_check() returns trigger language plpgsql as $$
begin
    new.plate_check_revision := gen_random_uuid();
    new.plate_check_area := null;
    delete from plate_references where printer_id = old.id;
    return new;
end
$$;

create trigger reset_plate_camera before update on printers
    for each row when (
        (old.address, old.serial, old.model) is distinct from (new.address, new.serial, new.model) or
        old.still_revision is distinct from new.still_revision or
        coalesce(old.camera_rotation, 0) <> coalesce(new.camera_rotation, 0)
    ) execute function reset_plate_check();
