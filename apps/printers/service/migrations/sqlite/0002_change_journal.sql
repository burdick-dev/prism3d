-- The single-writer baseline already allocates transactional positions and
-- keeps the last 1,024 changes. Verify the shared reader's input in place.
select position, kind, printer_id from printer_change_outbox limit 0;
