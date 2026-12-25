---
id: help.tailscale
title: Reach the workshop over Tailscale
---

Tailscale can give your workshop an HTTPS name on your private network, the tailnet. It doesn't create Prism3D profiles or let devices update stock. Limit network access to the people and devices you intend to admit.

Enable MagicDNS and HTTPS certificates for the tailnet. Choose **one** way to serve the workshop. If anyone has signed in before, [prepare for a name change](help:help.https-address#change-an-existing-name) first.

## Use Tailscale on the host

If the Compose host already belongs to the tailnet, run this on that host for the workshop's default port:

```sh
tailscale serve --bg 8080
```

Use the HTTPS address Serve reports as `PRISM3D_PUBLIC_URL`. [Apply the change](help:help.upgrades) to the existing installation.

## Give the workshop its own tailnet name

The workshop Compose package includes `deploy/compose/tailscale.yaml`. Use Docker Engine on Linux with `/dev/net/tun`. Don't rely on Docker Desktop or rootless Docker to distinguish individual client addresses. Don't combine this overlay with the telemetry overlay.

1. Create a Tailscale auth key for this machine. Supply it privately as `TS_AUTHKEY` for the first start. Set `TS_HOSTNAME` to the desired machine name, for example `prism3d`.
2. Set `PRISM3D_PUBLIC_URL` to its full HTTPS name, for example `https://prism3d.example.ts.net`. Substitute your own tailnet name.
3. Add the overlay to the same project and keep using it. For a workshop named `workshop` with no other overrides:

```sh
docker compose -p workshop -f compose.yaml -f deploy/compose/tailscale.yaml up -d --wait --no-build
```

Confirm the actual name in Tailscale. Keep the private `tailscale_state` volume and remove the auth key from the deployment environment after enrollment. From an allowed device, check the certificate and open `/login`. If you can't connect, check the machine is online and tailnet policy allows HTTPS before troubleshooting [sign-in](help:help.first-sign-in).

## Let a Spoolman client through

Only an Admin can change network trust. Skip these steps if you just want to open the workshop in a browser.

Open **Settings → General → Network** through the tailnet name. Under [Trusted proxies](help:settings.network#trusted-proxies), tell Prism3D which proxy to trust for the original client address.

- **Compose overlay:** Choose **Trust Tailscale serve** for the loopback addresses `127.0.0.1` and `::1`.
- **Serve on the host:** Verify the address shown for this request belongs exclusively to your forwarding proxy. Use **Add a proxy** for that address only if it supplies the true client address and untrusted clients can't impersonate it.

Under **Settings → Filament → Spoolman-compatible API**, [allow each approved client](help:filament.spoolman-access) at its own tailnet address. Set that client's server to the workshop HTTPS address followed by `/spoolman`. Check that it can list spools without changing stock.

> [!WARNING]
> Never allowlist loopback, a proxy or a shared gateway as a client. Doing so could grant every device behind it access to stock. If addresses overlap, review the existing entries instead of widening the range.

## Pick a device by name

This is optional. A machine auth key joins the tailnet; it isn't a device-list credential. In **Settings → General → Network**, find [Tailscale](help:settings.network#tailscale) and choose **Add a token**. Use a Tailscale API access token or an OAuth client ID and secret with device read permission. Then choose **Add from tailnet** in the Spoolman card.

Entries follow the device's addresses when the list refreshes. Failed reads keep the previous list. If a device leaves, remove its entries promptly: the last addresses stay allowed. **Remove token** stops updates but leaves the addresses in the allowlist.
