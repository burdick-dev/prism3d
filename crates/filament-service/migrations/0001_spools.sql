-- Spools as the filament app keeps them (#10, #123). The spools table came from prism3d's first
-- migration; this service owns it now. A shipped migration is never edited; a change is a new file.

-- Reusable spools are kept by type: a name and an empty weight. Which one a refill sits on is
-- recorded on the spool; how many of each you own is not tracked.
create table reusable_spool_types (
    id uuid primary key,
    name text not null check (length(btrim(name)) > 0),
    empty_weight_grams numeric(12, 3) not null check (empty_weight_grams >= 0),
    created_at timestamptz not null default now()
);

-- The short number printed on the label and used as the Spoolman id (ADR 0014). An identity
-- column fills any spools already here, and a number is never given out twice.
alter table spools add column number bigint generated always as identity;
alter table spools add constraint spools_number_key unique (number);

-- The net weight when new. Spools already here started with what they have left.
alter table spools add column starting_weight_grams numeric(12, 3);
update spools set starting_weight_grams = remaining_weight_grams;
alter table spools alter column starting_weight_grams set not null;
alter table spools add constraint spools_starting_weight_nonnegative check (starting_weight_grams >= 0);

-- How it was bought. Set when it is added and never changed.
alter table spools add column bought_as text not null default 'spool';
alter table spools alter column bought_as drop default;
alter table spools add constraint spools_bought_as check (bought_as in ('spool', 'cardboard', 'refill'));

-- What the filament sits on now: its own spool, with that spool's empty weight, or a reusable
-- spool type. A refill has no spool of its own, so it has no holder until it is put on one.
alter table spools add column own_spool_weight_grams numeric(12, 3);
alter table spools add column reusable_spool_type_id uuid references reusable_spool_types (id);
alter table spools add constraint spools_own_spool_weight_nonnegative check (
    own_spool_weight_grams is null or own_spool_weight_grams >= 0
);
alter table spools add constraint spools_refill_has_no_own_spool check (
    bought_as <> 'refill' or own_spool_weight_grams is null
);

alter table spools add column bought_on date;
alter table spools add column lot text check (lot is null or length(btrim(lot)) > 0);
alter table spools add column notes text check (notes is null or length(btrim(notes)) > 0);
-- prism3d never wrote spools, but a row written by hand could hold a blank seller; it would stop
-- this migration, and so startup.
update spools set seller = null where btrim(seller) = '';
alter table spools add constraint spools_seller_not_blank check (seller is null or length(btrim(seller)) > 0);

-- Used up and archived are one state. An archived spool leaves the lists and totals but keeps its
-- history; archiving with filament left needs a reason.
alter table spools add column archived_at timestamptz;
alter table spools add column archive_reason text;
-- A check that is null passes, so the reason's absence is tested with `is null`, never by length.
alter table spools add constraint spools_archive_reason_not_blank check (
    archive_reason is null or length(btrim(archive_reason)) > 0
);
alter table spools add constraint spools_archive_reason check (
    (archived_at is null and archive_reason is null)
    or (archived_at is not null and (remaining_weight_grams = 0 or archive_reason is not null))
);

create index spools_catalog_id_active on spools (catalog_id) where archived_at is null;

-- NFC UIDs and Bambu RFID trays. A spool keeps any number. Archiving releases them, so the same
-- tag can be linked to another spool; while linked, a tag belongs to one spool.
create table spool_tags (
    id uuid primary key,
    spool_id uuid not null references spools (id) on delete cascade,
    kind text not null check (kind in ('nfc', 'bambu_rfid')),
    value text not null check (length(btrim(value)) > 0),
    created_at timestamptz not null default now(),
    released_at timestamptz
);

create unique index spool_tags_linked_once on spool_tags (kind, value) where released_at is null;
create index spool_tags_spool on spool_tags (spool_id);
