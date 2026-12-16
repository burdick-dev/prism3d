-- Identity providers are listed in the deployment's providers file, read at start, and never
-- stored or edited here (ADR 0004). Their client secrets leave the database with them. Sign-ins
-- stay linked to profiles by issuer and subject, so a provider the file lists again works again.
-- A shipped migration is never edited; a change is a new file.

drop table identity_providers;
