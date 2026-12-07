-- More of what a printer reports, for the card's detail: layers, plate, fans, the nozzle rack,
-- filament units, door, Wi-Fi, and notices. Kept as one document, like toolheads and slots.

alter table printers add column details jsonb;
