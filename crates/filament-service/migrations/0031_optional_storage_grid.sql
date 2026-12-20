-- A 1 × 1 shelf or cabinet has no visible spots. Keep any saved first spot for
-- Return and later resizing, but omit it from both current paths and new moves.
create function spot_text(
    name text, column_count integer, row_count integer,
    spot_column integer, spot_row integer, ams_position integer
)
returns text language sql immutable as $$
    select case
        when column_count = 1 and row_count = 1 then name
        else spot_text(name, column_count, spot_column, spot_row, ams_position)
    end
$$;
