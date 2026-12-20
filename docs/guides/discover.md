# Set up Projects Discover

From your Prism3D checkout, `docker compose up --build -d` builds and starts the workshop, including Projects. Open `/projects/` at your workshop address. Bundled Projects reuses your Prism3D sign-in.

Discover search needs **two different keys**:

| Key | Who sets it and where |
| --- | --- |
| `PROJECT_DISCOVER_KEY` | The workshop operator sets this encryption key on the Projects service. It protects everyone's saved search credentials. It is not sent to a search provider. |
| Web search API key | Each person gets their own key from [Brave Search](https://api-dashboard.search.brave.com/documentation/quickstart) or [Mojeek](https://docs.mojeek.com/quickstart) and enters it in Prism3D Settings. |

Without `PROJECT_DISCOVER_KEY`, Projects can open, but Settings says **This server cannot use search credentials** and the API key field is disabled.

## Enable Discover search in Docker Compose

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

## Configure your search provider

1. Open **Library** and sign in if prompted. The Library needs your profile, but **Require sign-in** can stay off for the rest of the workshop. See [first sign-in](first-sign-in.md) if you haven't set up a profile.
2. Open **Settings → Library**. Under **Discover search**, choose the provider with which you've activated API access, paste that provider's **Web search API key**, then choose **Test and save**. Prism3D makes a small test query before storing the credential. Don't paste `PROJECT_DISCOVER_KEY` into this form.
3. Open **Library → Discover**, select which communities to search, and enter a query. Results open on the original site. You can add custom community domains in Settings; they don't need separate accounts or keys.

After saving, Settings shows the provider and connection status instead of the key field. A saved-key test reports its result separately from the last recorded status, and hitting the provider's request limit doesn't mark the key disconnected. Use **Test connection** to check the saved key or **Edit connection → Replace key** to enter a new one. A failed replacement test leaves the previous connection in place. If another session changes the key after you open **Remove key**, review the new connection before confirming again.

Your queries go to the provider you choose. Check its API plans, costs, and terms before setting up access; you only need one provider. When Brave Web Search supplies a thumbnail through Brave's image proxy, your browser loads it from Brave. Results without a thumbnail still show their title and any available excerpt. Prism3D doesn't save search history, make a separate image search, or download files from source sites. If you choose **Import this model** and save a project, Library retains that result's title, excerpt, and preview URL when available as fallbacks for details missing from the 3MF.
