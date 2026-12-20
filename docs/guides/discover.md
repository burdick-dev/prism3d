# Find models in Library → Discover

From a fresh checkout, `docker compose up --build -d` includes **SearXNG**. Open **Library → Discover** (`/projects/`) and sign in with your [Prism3D profile](first-sign-in.md). Built-in search needs neither a personal API key nor a community account. **Require sign-in** can stay off for the rest of the workshop.

1. Choose one search provider and select one or more model sites. **Settings → Library → Discover communities** lets you add public domains to your own filters.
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

If `/projects/` returns **404 after an upgrade**, check that `docker compose ps projects` shows the service running. If your bundled Caddy proxy was already running before the upgrade, recreate just the proxy to load the current routes: `docker compose up -d --no-deps --force-recreate proxy`. The workshop address is briefly unavailable while Caddy restarts.

In **Settings → Library → Search providers**, add a connection with your own [Brave Search](https://api-dashboard.search.brave.com/documentation/quickstart) or [Tavily](https://app.tavily.com/) API key, **not** `PROJECT_DISCOVER_KEY`. **Test and save** checks it before replacing anything. Each provider can be tested, changed and removed separately. Tests, searches and additional pages can consume credits. Check your provider's plan and terms.

**Manage** shows the saved connection without revealing its key. Tests and searches update that provider’s status. Hitting a request limit doesn’t mark the connection as broken. Use **Edit connection → Replace key** to enter a new key. A failed replacement leaves your previous connection in place. If another session changes the connection during a removal, review the new connection before confirming again.

Tavily Basic returns at most 20 candidates in one request. Brave supports up to ten pages of 20 candidates. Filtering and duplicate removal can reduce those numbers. [Serper](https://serper.dev/terms) is a business-to-business service, disabled by default. Only eligible deployments should set `PROJECT_SERPER_ENABLED=true` before bringing up Projects. Discover uses the first organic results page only for Serper; it does not assume additional pages or charges.

## Community accounts

Search keys are not community logins. This version doesn't connect to Bambu Cloud (MakerWorld), Printables, Thingiverse or MyMiniFactory. Sign in on the community site itself. Never supply its password or session cookie to Discover.

## Upgrading

Back up Postgres and the existing `PROJECT_DISCOVER_KEY` separately and stop older Projects instances before applying migration 19. Upgrade Projects and the Settings web app together. The migration keeps existing Brave credentials, connection health and custom communities and discards the retired Mojeek key. It does not revoke that key at its issuer. Do not downgrade against the upgraded database; restore the matching backup if you need to roll back.
