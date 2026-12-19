-- Spools whose filament is still to be chosen (ADR 0026), such as an invoice line no catalog color
-- matched: the name the seller gave it and the catalog colors it likely is, as
-- {"name": "Ocean Blue", "candidates": ["<color id>", ...]}. Such a spool is linked to no color and
-- has no copy of one until the person chooses its filament, which clears this.
alter table spools add column to_choose jsonb check (
    to_choose is null
    -- A missing name makes the test null, which a check passes, so it must be true.
    or coalesce(
        jsonb_typeof(to_choose->'name') = 'string' and length(btrim(to_choose->>'name')) > 0,
        false
    )
);
alter table spools add constraint spools_to_choose_alone check (
    to_choose is null or (catalog_id is null and details is null)
);
