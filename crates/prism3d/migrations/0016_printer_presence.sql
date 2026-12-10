-- When a printer was last heard from, and the short-lived lines the card shows after it comes back
-- or resumes (Figma, Event workflows): when it went quiet, when it came back, and when its job was
-- last paused and resumed. An offline poll keeps the last job and readings it saw.

alter table printers add column seen_at timestamptz;
alter table printers add column offline_since timestamptz;
alter table printers add column back_at timestamptz;
alter table printers add column paused_at timestamptz;
alter table printers add column resumed_at timestamptz;
