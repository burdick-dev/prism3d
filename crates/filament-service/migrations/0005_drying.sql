-- Drying runs typed by a person (#123 step 5.6). A run is in a dryer place or somewhere else that
-- is not a place, such as an oven, so its place may be empty. Notes say anything else. Recording a
-- run moves no spool.
alter table drying_entries alter column place_id drop not null;
alter table drying_entries add column notes text;
alter table drying_entries add constraint drying_entries_notes_not_blank check (
    notes is null or length(btrim(notes)) > 0
);

-- When a run was recorded or last corrected. A correction adds no run and no spool history, so
-- this is how a spool's page tells a read taken after a correction from one taken before it.
alter table drying_entries add column updated_at timestamptz not null default clock_timestamp();

-- A spool's page lists its runs, newest first.
create index drying_entry_spools_spool on drying_entry_spools (spool_id);
create index drying_entries_place on drying_entries (place_id, started_at);
