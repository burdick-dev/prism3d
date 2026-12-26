-- A release opts in explicitly. Existing clips stay inline until their
-- exact revision is successfully copied and linked.
create table timelapse_storage (
    singleton integer primary key check (singleton = 1),
    lineage uuid not null,
    contract_version integer not null
);

-- Keep intents even after cancellation, replacement or cascading job deletion.
-- Disappearance of a clip is not proof that Storage can discard its bytes.
create table timelapse_media (
    write_id uuid primary key,
    storage_id integer not null default 1 references timelapse_storage(singleton),
    source_clip uuid not null,
    source_revision uuid not null,
    operation_id uuid not null,
    purpose text not null check (purpose in ('capture', 'replace', 'copy', 'migrate')),
    location_id uuid not null,
    bytes integer not null check (bytes between 1 and 134217728),
    sha256 bytea not null check (octet_length(sha256) = 32),
    object_id uuid unique,
    unique (source_clip, purpose, operation_id)
);

alter table timelapses add column media_id uuid references timelapse_media(object_id)
    check (media_id is null or (state = 'ready' and video is null));
create unique index timelapse_media_link on timelapses(media_id) where media_id is not null;
