-- One-time login state. A shipped migration is never edited; a change is a new file.

create table login_attempts (
    state_hash text primary key,
    expires_at timestamptz not null
);
