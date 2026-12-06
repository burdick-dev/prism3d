-- Sign-in is a switch. A provider can be saved while the switch is off.

create table sign_in_policy (
    id boolean primary key default true check (id),
    required boolean not null default false
);

insert into sign_in_policy (required) values (false);
