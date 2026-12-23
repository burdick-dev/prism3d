-- An attributed first file is not a claim of authorship, nor necessarily a
-- 3MF. All pre-existing origin and exact-byte requirements remain in force.
alter table project_file_revisions
    drop constraint project_revision_provenance,
    add constraint project_revision_provenance check (
        (origin = 'external' and original is not null and saved_by is null
            and num_nonnulls(reviewed_by,captured_by) = 1 and save_id is null
            and (captured_by is null or parent_revision_id is not null))
        or (saved_by is not null and reviewed_by is null and captured_by is null and (
            (origin = 'manual_import' and source_url is not null and manifest is not null
                and parent_revision_id is null and save_id is null)
            or (origin in ('own_design','attributed_import') and original is not null
                and parent_revision_id is null and save_id is null)
            or (origin in ('local_upload','parent') and original is not null and save_id is not null
                and (origin = 'parent') = (parent_revision_id is not null))
        ))
    );

-- A restore copies the credit, not an independent grant. Evidence is kept
-- out of every projection used by the Library, working directory and ZIP.
create table project_usage_reviews (
    id uuid primary key default gen_random_uuid(),
    profile_id uuid not null,
    location_id uuid not null,
    basis text not null check (basis in ('own_design', 'permission')),
    uses jsonb not null check (uses @> '{"managed_storage":"allowed","editable_copy":"allowed"}'),
    evidence jsonb,
    check (basis = 'own_design' or evidence is not null)
);

create table project_revision_credits (
    revision_id uuid primary key references project_file_revisions(id),
    attribution jsonb not null,
    review_id uuid references project_usage_reviews(id)
);

-- Freeze only what was recorded. The original route did not distinguish
-- device from Inbox, and a missing claim is not the project's default.
insert into project_revision_credits (revision_id, attribution)
select r.id, jsonb_build_object(
    'method', 'legacy', 'acquired_at', r.saved_at,
    'user', jsonb_strip_nulls(jsonb_build_object(
        'creator', r.creator, 'license', r.license, 'source_url', r.source_url)),
    'embedded', jsonb_strip_nulls(jsonb_build_object(
        'creator', p.embedded->'creator', 'license', p.embedded->'license')))
from project_file_revisions r
left join project_revision_presentations p on p.revision_id=r.id;

create view project_revision_attribution as
select c.revision_id, c.attribution,
       case when u.id is not null then jsonb_build_object(
           'basis', u.basis, 'uses', u.uses,
           'in_scope', p.location_id=u.location_id and exists (
               select from project_members m where m.project_id=p.id and m.profile_id=u.profile_id
           ) and not exists (
               select from project_members m where m.project_id=p.id and m.profile_id<>u.profile_id
           )) end as permissions
from project_revision_credits c
join project_file_revisions r on r.id=c.revision_id
join project_files f on f.id=r.file_id
join projects p on p.id=f.project_id
left join project_usage_reviews u on u.id=c.review_id;
