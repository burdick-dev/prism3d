-- PrusaLink printers, and the username their Digest sign-in uses (Moonraker needs none).
-- A shipped migration is never edited; a change is a new file.

alter table printers
    drop constraint printers_protocol,
    add constraint printers_protocol check (protocol in ('moonraker', 'prusalink')),
    add column access_user text;
