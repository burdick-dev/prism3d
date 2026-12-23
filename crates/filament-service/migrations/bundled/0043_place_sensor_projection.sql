-- The split release publishes under a Host source hold and re-checks exact
-- owner-local bindings in the transaction that writes the observations. The
-- dryer triggers no longer need a local copy of the Host's source selection.
-- The detector and settings pass their currently held source ID for meter reads.
create or replace view dryer_meters as
    select place_id, source_id, revision, power, device_name
    from place_climate_bindings where power is not null;

create or replace view dryer_temperatures as
    select place_id, revision, source_id, temperature
    from place_climate_bindings where temperature is not null;

drop view home_assistant_source;
