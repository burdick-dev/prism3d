# Project migrations

The project service applies these migrations before it listens, with history in
`_project_migrations`. It does not require the printer or filament migrations.
`discover_settings` owns each profile’s search provider, encrypted credential
and custom communities. It does not store queries or search results.

The Library migration adds projects, their profile memberships, imported models
and files, and the manifest for each immutable revision. Blob bytes live in
object storage, not Postgres. An import receipt makes retries idempotent per
profile. The storage settings migration stores the workshop-wide bucket
connection with encrypted credentials and takes the destination lock with the
first committed import.
