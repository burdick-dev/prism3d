-- Operational usage evidence and a retained replay log are Machines data.
-- Leave old usage rows in place: their timestamps do not establish historical
-- occupancy and replaying them as new charges would duplicate accounting.
alter table jobs add column usage_progress double precision
    check (usage_progress between 0 and 1);

update jobs j set usage_progress = legacy.progress
from (select job_id, max(progress) as progress from job_usage group by job_id) legacy
where j.id = legacy.job_id;

create table machines_usage_stream (
    singleton boolean primary key default true check (singleton),
    source uuid not null default gen_random_uuid(),
    generation uuid not null default gen_random_uuid(),
    floor bigint not null default 0 check (floor >= 0),
    tail bigint not null default 0 check (tail >= floor)
);
insert into machines_usage_stream default values;

create table machines_usage_changes (
    position bigint primary key check (position > 0),
    record_version integer not null check (record_version between 1 and 65535),
    payload jsonb not null,
    -- Set only after a separate transaction can verify the revision is
    -- committed. This is a conservative bound on its age, not printer time.
    first_visible_at timestamptz
);
create index machines_usage_unstamped on machines_usage_changes (position)
    where first_visible_at is null;

create table job_usage_evidence (
    job_id uuid primary key references jobs (id) on delete cascade,
    evidence jsonb not null
);
