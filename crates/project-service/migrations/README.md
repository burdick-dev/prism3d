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

The Library presentation migration adds optional display data derived from a
saved 3MF and, for imports started in Discover, the selected result's fallback
text and preview URL. It doesn't change any stored revision or its manifest.

Migration 5 replaces the singleton bucket with named locations. The settings
row keeps the edit revision and default location. Existing projects reference
their previous destination; no blob data moves during the upgrade. The
service reconciles the deployment fingerprint before it starts listening.
Filesystem locations store a root alias and marker UUID, never an unrestricted
path supplied by a browser.

Migration 6 adds optional original archive metadata to the importing revision.
It records the filename at import, byte length and SHA-256. The revision already
records the profile, time and source attribution. Older revisions keep their
manifests and have no original; there is no backfill from rebuilt packages.

Migration 7 gives every file a project ID and makes its model association
optional. Existing files keep their models. A composite foreign key keeps an
associated model in the same project. A revision can reference a parent only
on the same file. Save order is unique per file and independent of ancestry.
Existing revisions are numbered in save order without inventing parents.
Non-3MF uploads use an exact blob without a package manifest. The unique
profile/save ID is a retry receipt, not a new Library entry. Upgrade all
Projects instances together before saving additional files.
