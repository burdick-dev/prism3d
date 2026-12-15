-- The catalog no longer carries FilamentColors.xyz's swatches, which we stopped trusting, so a
-- spool's copy no longer holds a swatch's measured color or transmission distance. Copies taken
-- before keep neither, and neither does a change a person made to them. Its photos were never
-- copied. A shipped migration is never edited; a change is a new file.
update spools
set details = jsonb_set(details, '{color}', (details -> 'color') - 'measured_hex' - 'measured_transmission_distance')
where jsonb_exists_any(details -> 'color', array['measured_hex', 'measured_transmission_distance']);

update spools
set details_edited = details_edited - 'color.measured_hex' - 'color.measured_transmission_distance'
where jsonb_exists_any(details_edited, array['color.measured_hex', 'color.measured_transmission_distance']);
