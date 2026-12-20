# Find models in Library → Discover

From a fresh checkout, `docker compose up --build -d` includes **SearXNG**. Open **Library → Discover** (`/library/discover`) and sign in with your [Prism3D profile](first-sign-in.md). Built-in search needs neither a personal API key nor a community account. **Require sign-in** can stay off for the rest of the workshop.

1. Choose one search provider. **Search in** starts with MakerWorld, Printables, Thingiverse, MyMiniFactory and Snapmaker Space selected unless your operator has replaced the default list. Deselect sites to narrow the search. To include other public model sites, add their domains in **Settings → Library → Discover communities**. These additions are private to your profile.
2. Enter a query and press **Search**. Changing provider keeps your query and sites without sending anything. The results still identify the provider that returned them. There is no automatic fallback.
3. **Load more** requests another page from the original provider where supported. The count is the number of distinct results loaded, not an estimate of all matching models. If a page fails, retry without losing earlier results. To avoid spending credits on repeated pages, Discover stops when every listing on a nonempty page is already displayed. If filtering removes the entire page, you can still continue when the provider offers another page.
4. Select a model to see the available pictures and longer excerpt. Opening the preview does not read the listing. **Open on site** opens it separately. **Save a link only** keeps a private reference in My Designs. [Import this model](projects-library.md#import-a-model) lets you review completed files or a ZIP after downloading them yourself. Transfer starts with **Save to Library**.

**Privacy:** SearXNG is private to the Compose stack, not offline. It sends submitted queries and site filters to Brave and Google. A hosted provider receives your query and site filters instead when selected. Your browser loads trusted previews from Brave's image proxy; results without a trusted picture still show the title and available text. Prism3D doesn't save search history or run a separate image search. A saved import can retain the selected title, short excerpt and preview URL as fallbacks for missing 3MF details, not the whole gallery.

## Run without SearXNG

To omit built-in search, use a current Docker Compose v2 with `!reset` support:

```sh
docker compose -f compose.yaml -f compose.no-searxng.yaml up --build -d
```

Keep both `-f` arguments on subsequent commands. Include any other override files explicitly. If retiring an existing instance, first stop and remove just that disposable service with `docker compose rm -sf searxng`. The override also tells Projects not to offer SearXNG. Simply stopping the container leaves it listed as installed but unavailable. Projects starts independently; if search fails, check `docker compose ps searxng`, retry or explicitly select a different configured provider.

Without SearXNG, each person needs **one** working hosted connection for Discover. Saved projects and manual imports remain available without search.

## Connect hosted search providers

The workshop operator sets `PROJECT_DISCOVER_KEY` to protect saved API keys. It is never sent to the search provider. Without it you cannot save or use personal API keys; built-in search still works.

If your workshop already has a `PROJECT_DISCOVER_KEY`, keep using that secret. Otherwise, create one once and save it outside the repository:

```sh
(
  set -euC
  umask 077
  key_dir="$HOME/.config/prism3d"
  mkdir -p "$key_dir"
  if [ ! -e "$key_dir/discover.key" ]; then
    openssl rand -base64 32 > "$key_dir/discover.key"
  fi
)
```

Keep a secure copy separate from the database backup. Changing the encryption key makes saved API keys unreadable until each person enters their key again. In a new shell, load the same secret before running Compose:

```sh
export PROJECT_DISCOVER_KEY="$(cat "$HOME/.config/prism3d/discover.key")"
docker compose up --build -d
```

If Projects is already running and all you changed is the encryption key, load it as above, then run `docker compose up -d --no-deps --wait projects` instead. It applies the new configuration without restarting the printer or filament service.

If `/library/discover` returns **404 after an upgrade**, check that `docker compose ps projects` shows the service running. If your bundled Caddy proxy was already running before the upgrade, recreate just the proxy to load the current routes: `docker compose up -d --no-deps --force-recreate proxy`. The workshop address is briefly unavailable while Caddy restarts.

In **Settings → Library → Search providers**, add a connection with your own [Brave Search](https://api-dashboard.search.brave.com/documentation/quickstart) or [Tavily](https://app.tavily.com/) API key, **not** `PROJECT_DISCOVER_KEY`. **Test and save** checks it before replacing anything. Each provider can be tested, changed and removed separately. Tests, searches and additional pages can consume credits. Check your provider's plan and terms.

**Manage** shows the saved connection without revealing its key. Tests and searches update that provider’s status. Hitting a request limit doesn’t mark the connection as broken. Use **Edit connection → Replace key** to enter a new key. A failed replacement leaves your previous connection in place. If another session changes the connection during a removal, review the new connection before confirming again.

Tavily Basic returns at most 20 candidates in one request. Brave supports up to ten pages of 20 candidates. Filtering and duplicate removal can reduce those numbers. [Serper](https://serper.dev/terms) is a business-to-business service, disabled by default. Only eligible deployments should set `PROJECT_SERPER_ENABLED=true` before bringing up Projects. Discover uses the first organic results page only for Serper; it does not assume additional pages or charges.

## Community accounts

Open **Settings → General → Connected accounts** or follow the shortcut from **Settings → Library**. Connections are optional and private to your Prism3D profile. They do not change public search, model previews, **Open on site** or the file handoff. A search key isn't a community login. Never enter a community password, verification code, cookie or access token in Prism3D.

**Prusa account (experimental).** When [Prusa account linking is enabled](../development/README.md#prusa-account-experimental), choose a connection name, then continue to Prusa to sign in. No cloud API key is needed. Return in the same browser and Prism3D profile within ten minutes. You can connect more than one account under different names.

After sign-in Prism3D looks for printers on that connection. Choose **Review printers** or **Not now**. You can also choose **Check for new printers** later, or start from **Add printer → Prusa Connect**. A failed lookup does not undo sign-in or affect Printables.

Select the printers you want and test them. Retry failures or continue with only the printers that passed. Check the names, locations and count before you confirm. Nothing is added automatically. Each printer is added for your profile, not everyone in the workshop.

On **Printers**, your Prusa Connect section shows the last checked state. Choose **Refresh** to check again. It does not continuously monitor jobs or offer cloud controls. Removing a printer from this section does not delete it at Prusa. Removing a connection removes its printers from your profile without changing anyone else's connections or the shared PrusaLink setup.

**Snapmaker Space** is a built-in **Search in** filter for `space.snapmaker.com`. If your operator has replaced the default sites, you can add that domain under **Discover communities**. Use **Open on site** to sign in with your [existing Snapmaker account](https://wiki.snapmaker.com/en/snapmaker_space/FAQ_for_Snapmaker_Space), choose a print profile and download the 3MF. Return to Discover to import the file. Prism3D doesn't link the account or sync your saved models.

**MyMiniFactory** supports connecting and checking an account when the operator has registered the workshop. In **Connected accounts**, choose **Connect**, then sign in and review consent on MyMiniFactory. Return in the same browser, signed into the same Prism3D profile, within ten minutes. The provider handles any MFA. Only the latest attempt can finish. A failed replacement leaves the existing connection intact.

This first integration verifies the grant only. MyMiniFactory describes its `basic` permission broadly: it can include private data and acting on your behalf. Prism3D does not use it to read your library, change anything on the site, fetch pictures, or download files. Decline if you don't want to grant that permission. **Test connection** checks whether access is still active. A request limit or outage is not a revocation. When access expires, use **Reconnect**. Prism3D doesn't retain refresh tokens.

**Disconnect** removes local access and cancels any pending replacement. Imported models and other connections stay in place. MyMiniFactory's published web flow doesn't document a revocation endpoint. To withdraw the site's authorization as well, manage app access at MyMiniFactory or contact its support.

### Enable MyMiniFactory as an operator

1. [Register a web application](https://www.myminifactory.com/pages/for-developers) for your workshop. Set its exact callback to `<PRISM3D_PUBLIC_URL>/api/projects/community-accounts/myminifactory/callback`. Use your HTTPS workshop origin, or `http://localhost:8080` for local use if accepted by the provider. Use this same origin to open Settings. The callback is a browser redirect, not a reason to expose Projects publicly.
2. Supply `PROJECT_MYMINIFACTORY_CLIENT_ID` and `PROJECT_MYMINIFACTORY_CLIENT_SECRET` through the Projects server's deployment environment. Generate a **separate** `PROJECT_COMMUNITY_KEY` once (32 random bytes in standard base64, e.g. `openssl rand -base64 32` sent directly to your secret manager). Keep it stable, back it up securely outside the repository and do not reuse `PROJECT_DISCOVER_KEY`. Losing it requires reconnecting.
3. Recreate Projects with those variables and the same Compose files you normally use. Projects reads `PRISM3D_PUBLIC_URL` (default `http://localhost:8080`). For Tailscale or another HTTPS reverse proxy, set it to the exact public origin used for workshop sign-in. Keep request bodies, authorization headers and OAuth callback query strings out of proxy logs. Don't publish rendered Compose configuration containing secrets.

An incomplete registration disables connection attempts without disabling search. If a workshop removes the integration, people can still disconnect stored grants. For the other communities, sign in on the original site. See the [permission decisions](../development/community-accounts.md).

## Upgrading

Back up Postgres and the existing `PROJECT_DISCOVER_KEY` separately and stop older Projects instances before applying migration 19. Upgrade Projects and the Settings web app together. The migration keeps existing Brave credentials, connection health and custom communities and discards the retired Mojeek key. It does not revoke that key at its issuer. Do not downgrade against the upgraded database; restore the matching backup if you need to roll back.
