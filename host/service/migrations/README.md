# Host owner database

The Host in the Workshop, standalone Filament and Supervisor ingress uses the
same owner schema. If `DATABASE_URL` is absent, Host opens `host.sqlite3` in
the working directory (override with `PRISM3D_HOST_SQLITE_PATH`). An explicitly
configured `DATABASE_URL` opts in to PostgreSQL. Empty, malformed, unreachable
or mismatched PostgreSQL settings are not permission to open SQLite. A failed
open or migration stops startup. The deployment permissions command uses the
same selection but requires an existing, migrated local-sign-in Host; it does
not create a database or accept a Supervisor Host.

The [Compose and Helm packages](../../../deploy/alpha/deployment.md#database-selection)
default to a persistent SQLite file per installed owner. Host selects its
engine independently: opting another owner into PostgreSQL does not change
where Host stores sign-in and settings.

The [PostgreSQL](postgres/0001_host.sql) and [SQLite](sqlite/0001_host.sql)
histories are paired under the same SQLx migration versions and have separate
checksums. The PostgreSQL baseline keeps its original bytes. Start SQLite on an
empty file. Do not reuse an app's database, copy SQLx history between engines,
import pre-Milestone 1 state or convert an existing installation in place.

The owner image contains sign-in policy, profiles and their external Machines
grants, login attempts, sign-in links and passkeys, enrollment/recovery
records, Host AI providers and sealed settings, and Home Assistant source
identity, revision and manual credentials. Supervisor credentials are supplied
at runtime, not copied into the database. The paired `0002_release_updates`
migrations add the local release-check consent, its revision and the last
successful comparison. No row means checks are off. The stored result is
specific to a product and installed version; it is never a source of update
authority. Opting out removes the row. Session cookies are not database
records. Machines device configuration and grants to equipment, Filament
inventory and bindings, Projects data, and the Production queue are not in
this image and remain independently migrated.

The paired `0003_installation_snapshots` migrations add the private request
journal. The record includes the release roster, the original build and, while
ready, the complete v1 inventory. It contains no grants or image bytes.
Treat every journal row in a restored image as historical, not a fresh
authorization, an active handoff or proof of completed cleanup.

## Recovery handoff

- **[#622](https://github.com/burdick-dev/prism3d/issues/622):** the
  [Host adapter](../../../docs/development/snapshots-v1.md#host-adapter)
  registers Host once. The [shared image adapter](../../../docs/development/snapshots-v1.md#image-version-1)
  checks the SQLx history and
  exports a SQLite online backup or a PostgreSQL logical image from one
  read-only repeatable-read transaction. The latter is JSON Lines, one
  `[table, row]` per record in migration dependency order, including migration
  history. Use PostgreSQL's record types from those exact migrations to
  interpret values, not a generic JSON import or `pg_restore`. Empty tables
  contribute no lines. Review the exporter table list on every migration.
  Staging prepends a private image ID; only the subsequent logical bytes are
  copied and hashed. Host caps an image at 64 MiB and refuses larger exports.
  Host owns no managed references today. Protect both image and manifest.
- **[Packaged Host](https://github.com/burdick-dev/prism3d/issues/544):**
  SQLite uses WAL, foreign keys and one owning process on a local filesystem,
  never a network share. New Unix files are private; protect the directory,
  existing database and sidecars as well. Validate external recovery in
  fresh disposable packages with the
  matching session and settings keys, origin and identity-provider configuration
  (or matching Supervisor integration), plus the other owners and their
  dependencies. Host and Machines check the settings key separately; matching
  one image does not validate the other.
- **Divergent recovery:** an older Host can name stale principals, grants or
  Home Assistant source revisions relative to surviving peers. A normal restart
  uses the same history, and stale IDs/revisions are not accepted as current.
  For a divergent restore, the recovery layer must establish lineage outside
  the restored stores, fence affected reads/writes, rotate the history and
  reconcile authority and source bindings before reopening them. Do not adopt
  newer references, clear holds from missing evidence, restore process-local
  proofs, or replay equipment commands. The coordinator does not implement
  deployment restore detection, a recovery command or a dispatch path.
