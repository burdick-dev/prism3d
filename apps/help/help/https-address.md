---
id: help.https-address
title: Give your workshop an HTTPS address
---

Choose a name people can keep using, before making passkeys or printing labels. Use a separate name for each installation, including standalone Filament. The address need not be open to the internet.

## Point the name at the proxy

1. Have your DNS service point the name at a reverse proxy with a certificate your devices trust. For a private name on a domain you control, you can prove ownership through DNS. Another option is [Tailscale](help:help.tailscale).
2. Forward the whole site from `/` to the bundled proxy. Preserve the host name, cookies, redirects, uploads, WebSockets and streaming responses. Keep the app and database ports private.
3. Tell Prism3D the exact address people open, including a nonstandard port if needed. Use an origin like `https://workshop.example.com`, without a path. This setting does not install a certificate.

With **Compose**, send traffic from a proxy on the same machine to `127.0.0.1:8080` for the workshop or `127.0.0.1:18080` for standalone Filament by default. For example, a separate Caddy running on the workshop host can use:

```caddyfile
workshop.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

Set `PRISM3D_PUBLIC_URL` for the workshop or `FILAMENT_STANDALONE_PUBLIC_URL` for standalone Filament. With **Helm**, route your HTTPS ingress to port 80 of the chart's Service and set `publicUrl` for either product.

Apply the settings by [recreating the same installation](help:help.upgrades). Open `/login` at the chosen address on another device. Check the name and certificate before entering a code. If asked to go to another address, compare the configured origin with the browser address.

## Why are passkeys missing?

Passkeys need HTTPS at a domain name. For local use, HTTP at `localhost` also works, but only on that machine. A bare IP address, even over HTTPS, won't work. Without passkey support at the configured address, a [provider](help:help.sign-in-providers) can allow setup but you can't turn on [Require sign-in](help:settings.sign-in).

## Change an existing name

Passkeys made at the old name won't work at the new one. Plan a short change window, separate from any upgrade.

1. Prepare the new certificate and provider callback addresses. Keep a way to restore the old settings and name.
2. Have each person sign in at the old name and make their own [Add a device code](help:help.regain-access). Each code lasts ten minutes.
3. Change the public address on the same installation. At the new name, each person opens `/login`, chooses **Adding a device?** and uses their code to add a passkey.
4. Test a fresh Admin sign-in. If a code expires, use an already linked provider or a saved personal recovery code, or revert the address change. Check old labels and replace those pointing to the old address.
