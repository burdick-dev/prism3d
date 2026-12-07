-- Bambu printers, the serial number that names their MQTT topics, and the printer's own
-- estimate of the time left in a job. A shipped migration is never edited; a change is a new file.

alter table printers
    drop constraint printers_protocol,
    add constraint printers_protocol check (protocol in ('moonraker', 'prusalink', 'bambu')),
    add column serial text,
    add column remaining_seconds double precision;
