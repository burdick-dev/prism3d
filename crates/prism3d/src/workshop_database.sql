-- This is a read-only startup fence, not a schema migration. An older bundle
-- could install Projects in the workshop store. Its data must stay there, and
-- the release must not start a new, empty Library alongside it.
do $$
begin
    if exists (
        select from pg_catalog.pg_class c
        join pg_catalog.pg_namespace n on n.oid = c.relnamespace
        where c.relkind in ('r', 'p', 'v', 'm', 'f')
          and n.nspname not in ('pg_catalog', 'information_schema')
          and not starts_with(n.nspname, 'pg_temp_')
          and (c.relname in ('_project_migrations', 'projects', 'community_accounts')
               or starts_with(c.relname, 'project_')
               or starts_with(c.relname, 'discover_'))
    ) then
        raise object_not_in_prerequisite_state using
            message = 'the legacy shared Projects database is not supported by this release; keep the database and Library storage intact';
    end if;
end
$$;
