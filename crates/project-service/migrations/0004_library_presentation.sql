-- Derived display data can be added to old imports without changing a revision.
create table project_revision_presentations (
    revision_id uuid primary key references project_file_revisions(id),
    embedded jsonb not null,
    discovery jsonb
);
