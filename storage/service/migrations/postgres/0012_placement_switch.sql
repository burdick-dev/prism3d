-- The publication and both write receipts retain their original identities.
-- NULL means the publication still serves its own bytes.
alter table storage_writes add column backing_object_id uuid
    references storage_writes(object_id)
    check (backing_object_id is null or (disposition = 1 and backing_object_id <> object_id));
