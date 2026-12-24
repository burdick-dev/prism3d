# Sign in to standalone Filament

Standalone Filament defaults to two persistent local SQLite files: one for Host
profiles and grants, and one for inventory. Use a separate session key and a
dedicated hostname. If opting either owner into PostgreSQL, never use a
workshop database or copy credentials.

See [alpha deployment](deployment.md) for external Postgres, Helm installation,
backups and [recovery](deployment.md#upgrade-and-restore). This package does not
upgrade existing pre-Milestone 1 databases.

## Disposable Compose sandbox

From the repository root, in a private shell:

```sh
export FILAMENT_STANDALONE_SESSION_KEY="$(openssl rand -base64 32)"
docker compose -f compose.filament.yaml config --quiet
docker compose -f compose.filament.yaml up --build --wait
docker compose -f compose.filament.yaml logs filament | grep 'Setup code'
```

Open <http://localhost:18080/login> in a separate browser profile. Cookies
on `localhost` are shared across ports. Use the newest setup code and enroll a
passkey or sign in with a configured provider to create the first Admin. Keep
the log private. No visitor becomes Admin just by opening the app.

Open `/` to go to **My spools**. Add a custom spool, pick one from the
catalog or import a collection. Guests can browse stock but must sign in
to change it. **Settings** always requires a profile, even when the
inventory is open. A link such as `/settings?category=filament` returns
to that tab after sign-in for an Admin.

Use **General** for appearance, personal devices and AI providers. Admins
also manage sign-in, People, Home Assistant, trusted proxies and Tailscale there.
**Filament** holds personal invoice model choices and, for Admins, API
clients and the Spoolman allowlist. Unavailable integrations have no
controls or background requests. The self-hosted app does not require a
printer, Library or Workspace.

Only Caddy publishes a port. Keep `filament_database` on local disk and retain
it across restarts. For a disposable PostgreSQL opt-in, add
`deploy/compose/filament.postgres.yaml`; each database service trusts its own
isolated sandbox network. `FILAMENT_STANDALONE_PORT` changes both
the loopback port and the default browser address. Behind a TLS proxy, set
`FILAMENT_STANDALONE_PUBLIC_URL` to the exact HTTPS origin before enrollment.
Keep the session key (base64 for at least 32 random bytes) for subsequent
commands. Changing it ends sessions. Avoid printing the expanded Compose config.
To discard this sandbox and its data:

```sh
docker compose -f compose.filament.yaml down -v
unset FILAMENT_STANDALONE_SESSION_KEY
```

## Private Helm deployment

Use an image built from the Dockerfile's `filament` target. Supply an existing
Secret with `PRISM3D_SESSION_KEY` and use a local disk storage class.
If setting `database.host=postgres` or `database.filament=postgres`, add the
corresponding `DATABASE_URL` or `PRISM3D_FILAMENT_DATABASE_URL` Secret entry.
Do not put credentials in Helm arguments. To render locally without installing
anything:

```sh
helm template sandbox deploy/charts/filament \
  --set image=prism3d-filament:local,publicUrl=https://filament.example.org,existingSecret=filament-auth
```

Replace the example image and origin before deployment. Route the entire HTTPS
origin to `filament-<release>` on port 80, preserving the host. This ClusterIP
reaches only Caddy. Filament listens on pod loopback. Read the setup code from
the `filament` container's log. Probe `/api/filament/health` through Caddy.

## Optional Home Assistant readings

Inventory and manual drying work without Home Assistant. On Compose or Helm,
an Admin can open **Settings → General → Home Assistant** and connect using
an address reachable from Filament and a long-lived access token. Use HTTPS
outside a trusted LAN. Filament tests the connection before saving and never
shows a saved token again. Protect its owner database and backups accordingly.
Connecting for sensors does not change how people sign in.

Add a sensor, select a device and link its measurements to a place.
Temperature and humidity can come from different devices. A dryer can also
show live power in watts and cumulative energy in kWh. These readings do not
switch the dryer on or off. Everyone with inventory access can see linked
readings in **Places**. An unavailable reading is not a zero or a failure
of the other sensors.

Replacing the token at the same address preserves links. After changing the
address, unlink old sensors and select them again, even if you switch back.
Unlink sensors before removing the connection. In the Home Assistant App
the connection is automatic: check the App configuration in Home Assistant
instead of entering a URL or token in Filament.

### Assisted drying

In **Places**, open a dryer and choose **Plan a session**. Members and
Admins can choose spools without changing their inventory locations.
Filament suggests a temperature and duration only if every chosen spool
has complete, matching guidance. If it is missing or differs, check the
manufacturer's instructions and consider drying the spools separately.
Confirm the temperature in °C and the duration in hours (for example,
`4.5` for four hours and thirty minutes).

Set and start the physical dryer yourself, then choose **Start session**.
If Filament already detected the run, choose **Add a plan** instead. It
keeps the original start time. Guests can monitor but cannot start or
finish sessions.

**View session** shows elapsed and remaining time. Reaching the target
is only a reminder: the timer continues, and Filament never switches the
dryer. Without a meter, choose **Finish session** and confirm when you
stopped the dryer. If automatic detection is enabled, sustained standby
can finish the same session. If readings stop during detected activity,
the assisted timer stays open until you confirm the finish yourself.

Spool history shows actual time separately from the target and any
measured peak temperature. Leaving the dryer and returning counts as
separate visits. **Correct session** changes times or participation, not
the original plan. Use **Record drying** for a run already in the past.

### Automatic drying

In **Places**, open a dryer and choose **Manage → Automatic detection**.
An Admin can turn this on separately for each dryer with a linked power
meter. This also works in bundled Prism3D. Operate the dryer yourself:
Filament only observes the meter, even when no browser is open.

Choose a start threshold above idle draw and a lower standby threshold.
Use whole seconds (1–86400) for each confirmation period. Set the start
period longer than a brief power spike, and the finish period longer than
a normal heater pause. Confirmation requires another reading. Filament
counts from the first sustained reading at or above start to the first
sustained reading at or below standby, including heater pauses. Wait for
the session to finish before changing detection settings.

The session shows peak watts and, when available, the difference between
cumulative kWh readings at the two boundaries. These belong to the dryer,
not each spool. Neither says how hot or dry the filament got. Put spools
in the right place in Filament: each receives only the time it was there.
Moving a spool by itself does not record drying.

If the meter becomes unavailable, is unlinked or goes 90 seconds without a
fresh reading, Filament leaves the finish unknown. It waits for confirmed
standby before detecting another session. A run with no known spools also
needs review. Neither adds spool history until a Member or Admin opens
**Review** on the dryer and supplies the missing details. You can decide
later, correct times and spools, or discard a false detection. Discarding
removes its entries from all participating spools, not manual or AMS runs.

## Optional settings key for AI providers

Manual entry and supported vendor invoices work without AI. For photos and
other invoices, connect a provider under **Settings → General → AI providers**.
Only an Admin can add a confirmed local service without credentials; everyone
signed in can use it. A provider with a key is private to its owner, even at a
local address. Choose a preferred model and optionally a different backup
under **Settings → Filament → Invoice reading**. Choices are personal.

If no vendor parser recognizes a file, choosing it sends it to your selected
model and, if that model fails, to your configured backup. Filament does not
store the file. Review the purchase before importing it into shared stock.
If you leave to set up a provider or model, choose the file again afterwards.

Without `PRISM3D_SETTINGS_KEY_FILE`, Filament can use only local models that
need no credentials. To save personal AI keys or subscription sign-ins,
generate a **separate settings key for each installation**. Never reuse the
session key or a workshop key. Each person connects their own providers;
do not copy credentials or encrypted records between installations.

Generate the file once outside the checkout, in a private directory. Back it
up securely, separate from the database. Do not print it, commit it or put its
contents in environment variables or Helm values.

```sh
(umask 077; set -C; openssl rand -hex 32 > "$HOME/filament-settings-key")
```

Mount it read-only on `filament`, never on the proxy. The file must be
readable by UID 10001 and contain 64 hex digits. A configured file that's
missing, unreadable or malformed prevents startup; an empty path is not
the same as omitting the variable.

**Compose:** Grant UID 10001 read access to the file on the host (for
example with a file ACL). Save this override as `$HOME/filament-settings.yaml`:

```yaml
# filament-settings.yaml
services:
  filament:
    environment:
      PRISM3D_SETTINGS_KEY_FILE: /run/secrets/filament-settings-key
    secrets: [filament-settings-key]
secrets:
  filament-settings-key:
    file: ${FILAMENT_STANDALONE_SETTINGS_KEY_FILE:?Set the host settings key path}
```

Keep the session key from the sandbox instructions. Include the override
on subsequent commands, alongside any sign-in provider override:

```sh
export FILAMENT_STANDALONE_SETTINGS_KEY_FILE="$HOME/filament-settings-key"
docker compose -f compose.filament.yaml -f "$HOME/filament-settings.yaml" config --quiet
docker compose -f compose.filament.yaml -f "$HOME/filament-settings.yaml" up -d --wait
```

**Helm:** Provision a separate Secret with the file under `key`. Add
`--set settingsKeySecret=filament-settings` to the render example, replacing
`filament-settings` with the Secret's name. The chart mounts only `key` at
`/run/filament/settings/key` and sets `PRISM3D_SETTINGS_KEY_FILE` to that path.

**Recovery:** If a different key was mounted while credentials were saved,
Filament refuses to save new credentials. Restore the original key and
restart Filament. A database backup alone cannot recover saved credentials.
Only if the original key is permanently lost, stop all Filament instances
using that database, mount a new key and start one instance once with
`PRISM3D_SETTINGS_KEY_REPLACE=true`. This removes provider connections whose
credentials cannot be decrypted, across all profiles. For Compose, prefix the
`up` command above with `FILAMENT_STANDALONE_SETTINGS_KEY_REPLACE=true`;
for Helm, set `settingsKeyReplace: true`. Immediately recreate Filament with
the new key and replacement **off** (repeat `up` without the prefix or set
`settingsKeyReplace: false`). Otherwise a later wrong mount can discard
credentials again. Restart any other instances with the same new key and
have each person reconnect their own accounts.

## Providers and access

Providers are optional. Use the [providers file format](sign-in-providers.md)
and register `<public origin>/login/callback`. In Compose, add an override with
`-f` after `compose.filament.yaml` to mount the file and its client secret files
read-only on `filament` (UID 10001). Set `FILAMENT_STANDALONE_PROVIDERS_FILE`
to the path **inside** the container. In Helm, set `providersSecret` to a
separate Secret containing `providers.toml` and each `client_secret_file` it
references under `/run/filament/providers/`. Restart Filament after changes.

Admins invite Members. Keep personal recovery codes offline. If no Admin can
sign in, run `filament-service permissions recover-admin` privately inside the
migrated `filament` container. Redeem the one-use code to make a new Admin;
it does not transfer an existing profile.

Client management requires an Admin and **Require sign-in**. The v1 API needs
that policy and a scoped token. [Spoolman](spoolman-clients.md) uses a separate
address allowlist. Neither receives browser cookies. Trust only outer proxies
that set `X-Forwarded-For` from the real connection. Never allowlist a shared
proxy or NAT address as a client.

Run `python3 -m tools.packaging.filament` with Docker Compose, Helm,
OpenSSL, jq and Mike Farah's yq v4 to check both configurations and exercise
the shared Caddy policy without starting Filament or contacting a cluster.
