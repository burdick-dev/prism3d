-- Device and entity IDs are meaningful only at the saved Home Assistant address.
alter table home_assistant_connection add unique (url);

create table printer_power_bindings (
    printer_id uuid primary key,
    connection_url text not null,
    device_id text not null,
    device_name text not null,
    plug_state text,
    power text,
    energy text,
    constraint printer_power_bindings_printer_fk
        foreign key (printer_id) references printers (id) on delete cascade,
    constraint printer_power_bindings_source_fk
        foreign key (connection_url) references home_assistant_connection (url)
        on update restrict on delete cascade,
    check (plug_state is not null or power is not null or energy is not null)
);
