---
id: help.sign-in-providers
title: Add a sign-in provider
---

You can use passkeys alone. A provider adds a way to sign in, not permission to join. Someone new still needs a setup or invite code. An Admin can see providers in **Settings → General → Sign-in**, but only the person running the deployment can change the list.

## Register the application

Register a separate client for each installation. Set the return address to the exact [public address](help:help.https-address) followed by `/login/callback`, for example `https://workshop.example.com/login/callback`. Save the client ID and store the client secret privately, outside the configuration file.

## Write providers.toml

Use one table per provider. In this workshop example, replace the client ID and put the secret in a separate file named `github-secret`:

```toml
[providers.github]
preset = "github"
client_id = "replace-with-client-id"
client_secret_file = "/run/prism3d/providers/github-secret"
```

- The preset can be `github`, `google` or `apple`. It supplies the protocol, addresses and response mode. Leave those fields out.
- For your own OpenID Connect provider, omit `preset`. Set `name` and `issuer` to the display name and issuer URL. Prism3D uses discovery.
- For OAuth without a preset, set `name`, `protocol = "oauth2"`, `authorize_url`, `token_url` and `user_url` instead. Use HTTPS for the provider addresses.
- Always supply `client_id` and exactly one secret source. Instead of a file, `client_secret_env` can name an environment variable available to the service. Never put the secret itself in the table.

## Make the files available

For **Compose**, put the two files in a private `providers` directory beside the product file. Make them readable by the service user (UID 10001). Save this workshop override as `providers.yaml` next to `compose.yaml`:

```yaml
services:
  prism3d:
    environment:
      PRISM3D_PROVIDERS_FILE: /run/prism3d/providers/providers.toml
    volumes:
      - ./providers:/run/prism3d/providers:ro
```

For standalone Filament, use service `filament` and replace `/run/prism3d` with `/run/filament` in both files. The override sets the container variable `PRISM3D_PROVIDERS_FILE` directly. If using the base file's `FILAMENT_STANDALONE_PROVIDERS_FILE` instead, set it to the container path and include only the mount in the override.

Add `-f providers.yaml` after your other Compose files and keep it in subsequent commands. Mount these files only on the sign-in service, never the proxy.

For **Helm**, put `providers.toml` and its referenced secret files in a Kubernetes Secret. Set `providersSecret` to its name. The chart mounts it at `/run/prism3d/providers` or `/run/filament/providers`. Use that directory in `client_secret_file`.

## Check a change

[Recreate the service](help:help.upgrades) to read the file. A missing mount, unreadable secret or invalid entry can stop startup. Check the private log for the file or provider name, correct it or restore the previous configuration, then try again.

In a signed-out window, open `/login` and check the provider's button. If the return fails, check the callback address, secret and issuer. If the account is unknown, use the original account or ask for an invite. Listing a provider doesn't turn on [Require sign-in](help:settings.sign-in).

Keep the table key stable. Before removing a provider, verify an alternative sign-in for everyone who depends on it, especially the last Admin. Remove its table and restart. Removing the issuer invalidates its sessions. Restoring it allows a fresh sign-in with the same account, not reuse of the old session.
