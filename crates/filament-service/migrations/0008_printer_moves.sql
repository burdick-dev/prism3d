-- Recording the moves a printer sees (ADR 0019, #12). A shipped migration is never edited; a change
-- is a new file.

-- When the spool was last placed where it is now: by a person's move, by adding it, or when a
-- printer saw it there. A printer's report moves a spool only when the spool was placed before the
-- printer saw what it reports, so a move a person records after that wins. Spools already here
-- take their last move, else when they were added.
alter table spools add column placed_at timestamptz;
update spools s set placed_at = coalesce(
    (select max(e.created_at) from spool_events e where e.spool_id = s.id and e.kind = 'moved'),
    s.created_at
);
alter table spools alter column placed_at set default now();
alter table spools alter column placed_at set not null;

-- Which report each spot in an AMS or on an external holder has had applied: the time the printer
-- saw what it reports there. A report is applied once, and never one older than the last. Keyed
-- by the place, so an AMS keeps its record when it moves to another printer. An external holder's
-- spot is position 1, as the printer service numbers it. Removing the place removes its record.
create table printer_reports_applied (
    place_id uuid not null references places (id) on delete cascade,
    position integer not null check (position > 0),
    seen_at timestamptz not null,
    primary key (place_id, position)
);
