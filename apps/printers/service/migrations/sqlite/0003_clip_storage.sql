-- A release opts in explicitly. Existing clips stay inline until their
-- exact revision is successfully copied and linked.
create table timelapse_storage (
    singleton integer primary key check (singleton = 1),
    lineage blob not null check (length(lineage) = 16),
    contract_version integer not null
) strict;

-- Keep intents even after cancellation, replacement or cascading job deletion.
-- Disappearance of a clip is not proof that Storage can discard its bytes.
create table timelapse_media (
    write_id blob primary key check (length(write_id) = 16),
    storage_id integer not null default 1 references timelapse_storage(singleton),
    source_clip blob not null check (length(source_clip) = 16),
    source_revision blob not null check (length(source_revision) = 16),
    operation_id blob not null check (length(operation_id) = 16),
    purpose text not null check (purpose in ('capture', 'replace', 'copy', 'migrate')),
    location_id blob not null check (length(location_id) = 16),
    bytes integer not null check (bytes between 1 and 134217728),
    sha256 blob not null check (length(sha256) = 32),
    object_id blob unique check (length(object_id) = 16),
    unique (source_clip, purpose, operation_id)
) strict;

alter table timelapses add column media_id blob references timelapse_media(object_id)
    check (media_id is null or (state = 'ready' and video is null));
create unique index timelapse_media_link on timelapses(media_id) where media_id is not null;
