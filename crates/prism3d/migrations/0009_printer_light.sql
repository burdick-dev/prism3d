-- Whether the printer's chamber light is on; null when it reports no light.
-- A shipped migration is never edited; a change is a new file.

alter table printers add column light_on boolean;
