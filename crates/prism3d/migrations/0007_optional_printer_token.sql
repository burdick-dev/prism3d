-- An API key is stored only when Moonraker requires one.

alter table printers drop constraint printers_connection;

alter table printers
    add constraint printers_connection check (
        access_token is null or address is not null
    );
