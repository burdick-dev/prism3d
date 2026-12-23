create or replace view filament_places as
    select id, code, kind, name, column_count, row_count, position, dehumidifier
    from places;
