-- Ephemeral invalidations, not a replay log. Concurrent transactions may
-- announce the same code independently. A unique key on notice would let an
-- older pending row suppress a write that commits after that row is drained.
create table filament_notices (
    notice text not null
);

-- Keep every existing trigger's choice of affected codes and kinds. The
-- owner drains only committed rows and coalesces them before broadcasting.
create or replace function notify_filament_change(kind text, id text) returns void
language sql volatile as $$
    insert into filament_notices (notice) values (kind || ':' || coalesce(id, ''));
$$;
