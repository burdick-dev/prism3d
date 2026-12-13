-- Spools an import added (#123, step 8): the app the file came from and the spool's id there, so a
-- later import of the same app's file skips it. The import writes one row for each spool it adds;
-- its preview reads them. A deleted spool takes its row with it. A shipped migration is never
-- edited; a change is a new file.
create table spool_imports (
    source text not null check (source in ('spoolman', 'filament_profiles')),
    source_id text not null check (length(btrim(source_id)) > 0),
    spool_id uuid not null references spools (id) on delete cascade,
    imported_at timestamptz not null default now(),
    primary key (source, source_id)
);

create index spool_imports_spool on spool_imports (spool_id);
