-- Drying entries an AMS records (#12). The printer service writes what each AMS reported about a
-- drying run to `ams_drying_runs` and `ams_drying_spots`; this service turns each spool that was in
-- a dried position into a drying entry of its own, in that AMS's place. A spool there for only part
-- of the run has only that part, so each spool's entry starts and lasts as long as it was there.
--
-- An entry from the AMS names its spot, `ams_spot_id`, a printer service id stored without a
-- foreign key (ADR 0015). A person cannot edit it. While the run goes on it has no length yet.

alter table drying_entries drop constraint drying_entries_place_kind_check;
alter table drying_entries add constraint drying_entries_place_kind_check check (
    place_kind in ('dryer', 'ams')
);

alter table drying_entries add column ams_spot_id uuid;
create unique index drying_entries_ams_spot on drying_entries (ams_spot_id)
    where ams_spot_id is not null;

alter table drying_entries alter column duration_seconds drop not null;
alter table drying_entries add constraint drying_entries_typed_duration check (
    ams_spot_id is not null or duration_seconds is not null
);
-- Only an entry from the AMS is in an AMS.
alter table drying_entries add constraint drying_entries_ams_place check (
    (place_kind = 'ams') = (ams_spot_id is not null)
);
