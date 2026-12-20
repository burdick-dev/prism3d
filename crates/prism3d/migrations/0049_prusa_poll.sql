-- The existing account check lease also serializes viewer-driven checks.
-- Provider failures delay the account; an unreadable detail delays only
-- that binding. Neither advances a snapshot's last successful check.
alter table prusa_accounts
    add column poll_retry_at timestamptz,
    add column poll_failures integer not null default 0;

alter table prusa_printers add column poll_retry_at timestamptz;

-- Older installations can have two addresses for one physical printer.
-- Never pick one by UUID or treat an ambiguous match as healthy.
create view prusa_local_matches as
select id, connection_revision, prusa_hardware, status, seen_at
from (
    select id, connection_revision, prusa_hardware, status, seen_at,
           count(*) over (partition by prusa_hardware) as matches
    from printers
    where protocol = 'prusalink' and address is not null and prusa_hardware is not null
) reported
where matches = 1;

-- Use the same eligibility at checkout, before each detail and on save.
-- A local reading newer than the snapshot gets one immediate fallback
-- check after losing the connection, still subject to failure backoff.
create view prusa_poll_due as
select p.profile_id, p.account_id, p.verified_revision, p.id, p.checked_at,
       p.provider_id, p.organization_id, p.hardware
from prusa_printers p
left join prusa_local_matches l on l.prusa_hardware = p.hardware
where (p.poll_retry_at is null or p.poll_retry_at <= now())
  and l.status is distinct from 'connected'
  and (
      p.checked_at + case
          when p.online is false or upper(p.state) = 'OFFLINE' then interval '10 minutes'
          when upper(p.state) = 'PRINTING' then interval '30 seconds'
          when upper(p.state) in ('PAUSED','ATTENTION','ERROR','FAILED','STOPPED','FINISHED')
              then interval '60 seconds'
          else interval '5 minutes'
      end <= now()
      or l.seen_at > p.checked_at
  );
