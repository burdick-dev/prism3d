-- Moonraker connection fields. A shipped migration is never edited; a change is a new file.

alter table printers
    add column protocol text not null default 'moonraker',
    add column address text,
    add column access_token text,
    add column status text,
    add column job_state text,
    add column job_name text,
    add column job_progress double precision,
    add constraint printers_protocol check (protocol in ('moonraker')),
    add constraint printers_connection check (
        (address is null and access_token is null)
        or (address is not null and access_token is not null)
    );
