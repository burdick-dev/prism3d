-- Removing a Home Assistant connection must not silently detach printer power bindings.
alter table printer_power_bindings
    drop constraint printer_power_bindings_source_fk,
    add constraint printer_power_bindings_source_fk
        foreign key (connection_url) references home_assistant_connection (url)
        on update restrict on delete restrict;
