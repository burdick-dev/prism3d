-- Legacy snapshots have a save time but no evidence of when the read began.
-- Never infer their job from checked_at, which can be later than a job change.
alter table prusa_printers add column observed_at timestamptz;

-- Keep the existing cloud-only and outage policy, including prompt fallback
-- on loss of local connectivity. Only healthy matches use the second path.
alter view prusa_poll_due rename to prusa_fallback_due;

-- A connected match can supplement a real PrusaLink report, not a setup
-- probe. Read the local fields only through the unambiguous hardware match.
-- All successful details check firmware and nozzle diameter, even when
-- Connect omits them. Missing metadata alone never accelerates the daily read.
create view prusa_poll_due as
select f.*, false as supplement from prusa_fallback_due f
union all
select p.profile_id, p.account_id, p.verified_revision, p.id, p.checked_at,
       p.provider_id, p.organization_id, p.hardware, true as supplement
from prusa_printers p
join prusa_local_matches l on l.prusa_hardware = p.hardware
join printers s on s.id = l.id
where (p.poll_retry_at is null or p.poll_retry_at <= now())
  and l.status = 'connected' and l.seen_at is not null
  -- A provider limit aborts the entire batch. Publish fallback readings
  -- before attempting any optional detail on the same verified account.
  and not exists (
      select from prusa_fallback_due f
      where f.profile_id = p.profile_id and f.account_id = p.account_id
        and f.verified_revision = p.verified_revision
  )
  and s.job_state in ('printing','paused','standby','complete','cancelled','error')
  and p.checked_at + case
      when s.bed_temp is not null and s.details->>'bed_target' is not null
       and s.toolheads->0->>'temperature' is not null and s.toolheads->0->>'target' is not null
       and (s.job_state not in ('printing','paused')
            or (s.job_progress is not null and s.remaining_seconds is not null))
          then interval '24 hours'
      when p.online is false or upper(p.state) = 'OFFLINE' then interval '10 minutes'
      when s.job_state = 'printing' then interval '30 seconds'
      when s.job_state = 'paused' then interval '60 seconds'
      else interval '5 minutes'
  end <= now();

-- Only advertise demand when checkout can take the account lease. Keep this
-- separate from binding eligibility: the detail and save checks run while
-- the poll itself owns the account.
create function prusa_poll_ready(a prusa_accounts) returns boolean
language sql stable as $$
    select ((a).check_id is null or (a).check_until < now())
       and ((a).poll_retry_at is null or (a).poll_retry_at <= now())
$$;
