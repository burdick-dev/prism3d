-- Machine-local portions of retired migrations 0028 and 0050.
alter table printer_positions
    add column note text,
    add column remaining double precision,
    add column unreported boolean not null default false;

-- A PrusaLink external holder has no occupancy sensor.
update printer_positions pp set unreported = true
from printers p
where pp.printer_id = p.id and p.protocol = 'prusalink' and pp.holder = 'external';
