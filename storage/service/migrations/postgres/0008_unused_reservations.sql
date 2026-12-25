-- An abandoned reservation in state 0 never started I/O, or its only
-- candidate was confirmed discarded. Keep the receipt for exact retries.
with unused as (
    select location_id, sum(greatest(bytes, 4096)) as credit
    from storage_writes
    where disposition = 2 and state = 0
    group by location_id
)
update storage_locations
set charged_bytes = charged_bytes - unused.credit,
    pending_bytes = pending_bytes - unused.credit
from unused where storage_locations.id = unused.location_id;
