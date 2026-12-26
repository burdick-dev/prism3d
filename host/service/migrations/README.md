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

## Recovery handoff

- **[#622](https://github.com/burdick-dev/prism3d/issues/622):** register Host
  once in the [installation snapshot roster](../../../docs/development/snapshots-v1.md).
  Its consistent image is a SQLite online backup or a consistent PostgreSQL
  export, with the exact Host schema/history and engine format identified in the
  manifest. Capture it at the coordinated cut; never copy a live SQLite file or
  treat independently timed dumps as equivalent. There are no Host-owned
  managed object versions to pin today. Protect the private image; list required
  key and external dependency identities, not actual secrets, paths or URLs.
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
  proofs, or replay equipment commands. This port does not implement a snapshot
  coordinator, restore detector, recovery command or dispatch path.
