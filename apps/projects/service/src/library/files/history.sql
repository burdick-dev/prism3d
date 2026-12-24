-- Do not include manifests, bucket keys or the contents of any file.
select f.id, f.model_id, f.file_name, f.kind,
    jsonb_agg(jsonb_build_object(
        'id', r.id, 'parent_revision_id', r.parent_revision_id,
        'derivation', lineage.derivation, 'attribution', a.attribution,
        'file_name', coalesce(r.original->>'file_name', f.file_name),
        'size', r.original->'size', 'sha256', r.original->'sha256',
        'automatic', r.captured_by is not null, 'pinned', r.pinned,
        'age_us', (extract(epoch from now()-r.saved_at)*1000000)::bigint,
        'day', to_char(r.saved_at at time zone 'UTC','YYYYMMDD')::integer,
        'saved_at', r.saved_at, 'saved_by', r.saved_by, 'origin', r.origin
    ) || case when r.saved_by=$1 and r.source_artifact_id is not null then
        jsonb_build_object('source_artifact_id',r.source_artifact_id)
        when source_member.profile_id is null then '{}'::jsonb else
        jsonb_build_object('source_revision', jsonb_build_object(
            'project_id', source_member.project_id, 'revision_id', r.source_revision_id))
        end order by r.revision_number) as revisions
from project_members member
join project_files f on f.project_id = member.project_id
join project_file_revisions r on r.file_id = f.id
left join project_revision_lineage lineage on lineage.revision_id = r.id
left join project_revision_credits a on a.revision_id=r.id
left join project_file_revisions source on source.id=r.source_revision_id
left join project_files source_file on source_file.id=source.file_id
left join project_members source_member
    on source_member.project_id=source_file.project_id and source_member.profile_id=$1
where member.profile_id = $1 and member.project_id = $2
group by f.id order by min(r.saved_at), f.id
