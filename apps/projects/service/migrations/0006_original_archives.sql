-- A revision's package manifest identifies its parts, not the enclosing ZIP.
-- Leave pre-upgrade revisions null: rebuilding cannot recover the original bytes.
alter table project_file_revisions
    add column original jsonb,
    add constraint valid_original check (
        original is null or (
            jsonb_typeof(original) = 'object'
            and jsonb_typeof(original->'file_name') = 'string'
            and length(original->>'file_name') > 0
            and jsonb_typeof(original->'size') = 'number'
            and (original->>'size')::bigint > 0
            and original->>'sha256' ~ '^[0-9a-f]{64}$'
        ) is true
    );
