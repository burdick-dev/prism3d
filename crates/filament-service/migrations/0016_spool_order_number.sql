-- The order number a spool was bought under, as the seller gave it: optional, and never blank, as
-- seller and lot are. Order numbers already typed into notes stay there. A shipped migration is
-- never edited; a change is a new file.
alter table spools add column order_number text
    check (order_number is null or length(btrim(order_number)) > 0);
