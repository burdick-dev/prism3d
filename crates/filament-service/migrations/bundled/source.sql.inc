-- Legacy detector view definitions require this relation while SQLx applies
-- 0038 and 0039. No Host data is stored here. 0043 removes that dependency.
create view home_assistant_source as
    select null::text as url, null::uuid as source_id where false;
