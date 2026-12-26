# Alpha provider file reference

For current setup instructions, see [Add a sign-in provider](https://prism3d.app/docs/help/sign-in-providers/).
This reference covers the file fields and migration from older deployments.
Settings shows providers but never edits them ([ADR 0004](../../docs/adr/0004-oidc-sign-in.md)).

Set `PRISM3D_PROVIDERS_FILE` to the file's path. Without it, no provider is offered. A file Prism3D cannot read, or a provider in it that is not right, stops the start with a message naming the provider.

## The file

Each provider is a TOML table under `providers`, named by a key you choose. The key is how Prism3D knows the provider between starts: renaming it signs out whoever signed in with it.

```toml
[providers.github]
preset = "github"
client_id = "Iv1.abc"
client_secret_file = "/run/secrets/github-client-secret"

[providers.idm]
name = "Aurora"
issuer = "https://idm.example/oauth2/openid/prism3d"
client_id = "prism3d"
client_secret_env = "IDM_CLIENT_SECRET"
```

| Field | Meaning |
| --- | --- |
| `preset` | `google`, `apple` or `github`. It fills the protocol, addresses and response mode, which the entry then leaves out. |
| `name` | What the sign-in page shows. Required without a preset; with one, it replaces the preset's name. |
| `protocol` | `oidc` (the default) or `oauth2`. |
| `issuer` | An OIDC provider's issuer. Prism3D reads the rest from its discovery document. |
| `authorize_url`, `token_url`, `user_url` | An OAuth provider's three addresses. |
| `scope` | The scope asked for. A preset sets one; this replaces it. |
| `response_mode` | `query` (the default) or `form_post`. |
| `client_id` | The client id the provider gave the workshop. |
| `client_secret_file` | A file holding the client secret. Its trailing newline is not part of it. |
| `client_secret_env` | An environment variable holding the client secret. |

Every address is https, or http at `localhost`. Each provider names exactly one of `client_secret_file` and `client_secret_env`. A secret file suits Kubernetes, which mounts Secrets as files; an environment variable suits Compose. The file itself holds no secret, so it can sit beside the rest of the deployment's configuration.

Register the workshop with each provider using the return address `<PRISM3D_PUBLIC_URL>/login/callback`.

## Compose

A `compose.override.yaml` beside `compose.yaml` is read with it:

```yaml
services:
  prism3d:
    environment:
      PRISM3D_PROVIDERS_FILE: /etc/prism3d/providers.toml
      IDM_CLIENT_SECRET: ${IDM_CLIENT_SECRET}
    volumes:
      - ./providers.toml:/etc/prism3d/providers.toml:ro
      - ./github-client-secret:/run/secrets/github-client-secret:ro
```

## Kubernetes

Mount the file from a ConfigMap and each secret from a Secret, then point `PRISM3D_PROVIDERS_FILE` at the file and each `client_secret_file` at its secret.

## Upgrading from providers saved in Settings

Earlier versions kept providers, client secrets included, in the database, where Settings edited them. The first start of this version removes them. Before upgrading, list each one in the providers file, with its client secret from the provider's own console, since Settings never showed a saved secret. People's sign-ins stay linked to their profiles, so a provider listed again with the same issuer works as before.

## Removing a provider

Removing a provider from the file, then restarting, stops it being offered. When an issuer is no longer configured, the host invalidates its session links. Listing the same issuer again lets people sign in to their existing profiles, but does not restore their old sessions. A profile cannot be removed while no one left could sign in, and a sign-in with a provider the file no longer lists does not count.
