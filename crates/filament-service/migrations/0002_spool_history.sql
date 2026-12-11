-- A spool's history (#123 step 5.3): every change to it, newest last. Edits, weighings, holder
-- changes, used up, archiving and putting it back each add a row; nothing here is changed or
-- removed afterwards. Deleting a spool added by mistake removes its history with it.
create table spool_events (
    id uuid primary key,
    spool_id uuid not null references spools (id) on delete cascade,
    kind text not null check (
        kind in ('added', 'edited', 'weighed', 'holder', 'used_up', 'archived', 'restored')
    ),
    -- What changed, for the history to read back: weights before and after, the holder's name
    -- and empty weight, the edited fields, or why it was archived.
    detail jsonb not null default '{}',
    created_at timestamptz not null default now(),
    -- The order changes happened in. Changes stored together share `created_at`.
    position bigint generated always as identity
);

create index spool_events_spool on spool_events (spool_id, position);

-- Spools already here start their history the day they were added.
insert into spool_events (id, spool_id, kind, detail, created_at)
select gen_random_uuid(), id, 'added',
       jsonb_build_object('grams', starting_weight_grams, 'bought_as', bought_as),
       created_at
from spools
order by number;

-- A spool sits on its own spool or on a reusable spool type, never both.
alter table spools add constraint spools_one_holder check (
    own_spool_weight_grams is null or reusable_spool_type_id is null
);
