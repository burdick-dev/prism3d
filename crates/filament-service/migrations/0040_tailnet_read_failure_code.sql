-- Keep any previous explanation; the next read records its code alongside it.
alter table tailscale_connection add column read_failure_code text;
