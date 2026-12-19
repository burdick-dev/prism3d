-- The printer service saves the fleet's default layout on each local profile.
alter table profiles add column fleet_default_view text not null default 'cards'
    check (fleet_default_view in ('cards', 'compact'));
