-- The last projected Storage edit precondition, not credentials or custody.
-- Existing projections are reconciled before accepting the next Settings edit.
alter table project_storage_locations add column storage_revision uuid;
