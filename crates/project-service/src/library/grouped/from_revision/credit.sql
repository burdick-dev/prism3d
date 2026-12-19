-- Freeze only public claims. The source pointer stays on the revision, not
-- in the JSON also used in working folders and downloadable archives.
with recursive required(id) as (
    select $1::uuid
    union
    select e.source from required r join project_revision_edges e on e.child=r.id
), credits as (
    select c.revision_id, c.attribution, u.basis
    from required r join project_revision_credits c on c.revision_id=r.id
    join project_usage_reviews u on u.id=c.review_id
), records as (
    -- A chain of copies must stay flat. Do not duplicate shared inputs.
    select attribution - 'source_credits' as credit from credits
    union
    select jsonb_array_elements(attribution->'source_credits') from credits
)
select (select bool_and(basis='own_design') from credits) as own,
       (select attribution->'user' from credits where revision_id=$1) as supplied,
       (select attribution->'embedded' from credits where revision_id=$1) as embedded,
       case when sum(octet_length(credit::text)) <= 1048576
            then jsonb_agg(credit order by credit) end as sources
from records
