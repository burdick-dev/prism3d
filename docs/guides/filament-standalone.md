# Sign in to standalone Filament

Standalone Filament keeps its own profiles, grants and inventory. Use an empty
Postgres database, a separate session key and a dedicated hostname. Never point
it at a workshop database or copy anyone's credentials.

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

Use **General** for appearance and personal devices. Admins also manage
sign-in, People, trusted proxies and Tailscale there. **Filament** holds
API clients and the Spoolman allowlist. Unavailable integrations have no
controls or background requests. The self-hosted app does not require a
printer, Library or Workspace.

Only Caddy publishes a port. Postgres trusts its isolated sandbox network;
do not add other containers to it. `FILAMENT_STANDALONE_PORT` changes both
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
Secret with `DATABASE_URL` for a private standalone Postgres database and
`PRISM3D_SESSION_KEY` for this installation. Do not put their values in Helm
arguments. To render locally without installing anything:

```sh
helm template sandbox docker/filament \
  --set image=prism3d-filament:local,publicUrl=https://filament.example.org,existingSecret=filament-auth
```

Replace the example image and origin before deployment. Route the entire HTTPS
origin to `filament-<release>` on port 80, preserving the host. This ClusterIP
reaches only Caddy. Filament listens on pod loopback. Read the setup code from
the `filament` container's log. Probe `/api/filament/health` through Caddy.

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

Run `sh scripts/check-filament-deployment.sh` with Docker Compose, Helm,
OpenSSL, jq and Mike Farah's yq v4 to check both configurations and exercise
the shared Caddy policy without starting Filament or contacting a cluster.
