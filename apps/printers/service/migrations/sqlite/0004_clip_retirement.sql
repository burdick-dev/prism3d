-- 0: protected, 1: owner committed retirement, 2: Storage acknowledged.
-- The immutable write UUID also names this one operation in the separate
-- release namespace. Never infer a decision for pre-existing orphan rows.
alter table timelapse_media add column retirement integer not null default 0
    check (retirement in (0, 1, 2));
create index timelapse_retirement_queue on timelapse_media(write_id) where retirement = 1;

-- Include parent job cascades. Copies have their own object, even when the
-- original clip is their source, and must not follow the original's deletion.
create trigger retire_deleted_clip after delete on timelapses begin
    update timelapse_media set retirement = 1
    where retirement = 0 and (object_id = old.media_id or
        (source_clip = old.id and object_id is null));
end;
create trigger retire_replaced_clip after update of media_id on timelapses
when old.media_id is not new.media_id begin
    update timelapse_media set retirement = 1
    where retirement = 0 and (object_id = old.media_id or
        (source_clip = old.id and object_id is null));
end;

create trigger retire_deleted_render after delete on timelapse_renders begin
    update timelapse_media set retirement = 1
    where source_clip = old.clip_id and operation_id = old.id
      and purpose in ('replace','copy') and object_id is null and retirement = 0;
end;
create trigger retire_failed_render after update of state on timelapse_renders
when new.state = 'failed' begin
    update timelapse_media set retirement = 1
    where source_clip = old.clip_id and operation_id = old.id
      and purpose in ('replace','copy') and object_id is null and retirement = 0;
end;
