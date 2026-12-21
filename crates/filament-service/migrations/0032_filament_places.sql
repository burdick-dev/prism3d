-- One place name for inventories, labels, moves, imports and integrations. The
-- standalone baseline records version 0. Never infer the product from whether a
-- printer table happens to exist: a broken bundle must fail its migration.
do $$
begin
    if exists (select 1 from _filament_migrations where version = 0) then
        create view filament_places as
            select id, code, kind, name, column_count, row_count, position, dehumidifier
            from places;
    else
        create view filament_places as
            select p.id, p.code, p.kind, place_name(p.name, p.label, pr.name) as name,
                   p.column_count, p.row_count, p.position, p.dehumidifier
            from places p left join printers pr on pr.id = p.printer_id;
    end if;
end
$$;
