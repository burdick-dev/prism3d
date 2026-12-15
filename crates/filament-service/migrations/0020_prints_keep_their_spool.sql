-- A print names the spool it charged, so deleting that spool must not delete the print with it.
-- With the print gone, this service would see the job's record at that spot as new and charge
-- it to whichever spool is there now. A spool with a print is refused like one with drying, until
-- deleting with a replacement spool exists (ADR 0021). A shipped migration is never edited.
alter table spool_prints drop constraint spool_prints_spool_id_fkey;
alter table spool_prints
    add constraint spool_prints_spool_id_fkey foreign key (spool_id) references spools (id);
