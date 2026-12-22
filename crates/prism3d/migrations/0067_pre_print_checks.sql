-- Existing reference photos did not grant permission for automatic photography.
alter table printers
    add column pre_print_enabled boolean not null default false,
    add column preparation_job uuid,
    add column preparation_result text check (preparation_result in
        ('checking','match','change','lighting','alignment','proportions','unavailable'));

-- Run after reset_plate_camera. A result belongs only to one uninterrupted
-- preparation, never to a later job that happens to use the same file name.
create function reset_pre_print_check() returns trigger language plpgsql as $$
begin
    if new.plate_check_area is null then
        new.pre_print_enabled := false;
    end if;
    if new.preparation_job is null
       or (old.plate_check_revision, old.connection_revision, old.job_name)
          is distinct from (new.plate_check_revision, new.connection_revision, new.job_name)
       or (new.pre_print_enabled, new.status, new.job_state, new.details->>'layer')
          is distinct from (true, 'connected', 'printing', '0')
       or new.details->>'preparing' is null then
        new.preparation_job := null;
        new.preparation_result := null;
    end if;
    return new;
end
$$;

create trigger reset_pre_print before update on printers
    for each row when (new.pre_print_enabled or old.preparation_job is not null)
    execute function reset_pre_print_check();
