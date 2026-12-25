-- SQLite already has the pending table. Verify the relay's input without
-- changing any rows; only the owning process clears notices at startup.
select notice from filament_notices limit 0;
