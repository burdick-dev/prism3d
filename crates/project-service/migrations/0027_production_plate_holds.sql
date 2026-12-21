-- NULL is a whole-input hold, including every existing reference. Never
-- infer a plate from package order. Released rows retain their binding.
alter table project_production_references
    add column plate_number bigint check (plate_number between 1 and 4294967295);
