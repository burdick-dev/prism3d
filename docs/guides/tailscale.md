# Put the workshop on your tailnet

[Tailscale](https://tailscale.com/kb/1282/docker) can run beside Prism3D in its own container and join the workshop to your tailnet. Devices on the tailnet then reach it at its own tailnet name, `https://prism3d.<tailnet>.ts.net`, and printers on the tailnet can use the [Spoolman-compatible API](spoolman-clients.md) by their tailnet addresses ([ADR 0025](../adr/0025-trusted-proxies-and-tailscale.md)).

This needs Docker Engine on Linux, with `/dev/net/tun`. Docker Desktop and rootless Docker hide the address a request came from, so the allowlist can't tell printers apart there.

## Join the tailnet

1. In the Tailscale admin console, turn on MagicDNS and [HTTPS certificates](https://tailscale.com/kb/1153/enabling-https), and make an [auth key](https://tailscale.com/kb/1085/auth-keys).
2. Put the key in an `.env` file beside `compose.yaml`, and never commit it. Choose the workshop's tailnet name here as well:

   ```sh
   TS_AUTHKEY=tskey-auth-…
   TS_HOSTNAME=prism3d
   PRISM3D_PUBLIC_URL=https://prism3d.<tailnet>.ts.net
   ```

3. Start Prism3D with both Compose files:

   ```sh
   docker compose -f compose.yaml -f deploy/compose/tailscale.yaml up -d
   ```

Tailscale keeps the machine's identity on the `tailscale_state` volume, so you can remove the key from `.env` once the machine has joined. Prism3D never stores the key. The workshop still answers at `http://localhost:8080` on the machine itself.

If people used the workshop at another address before, [move their passkeys](https-address.md#then-turn-sign-in-on) to the new name.

## Let printers on the tailnet in

The tailnet name is served by `tailscale serve` inside the Tailscale container. It passes each request on over loopback, so Prism3D sees every one come from `127.0.0.1` or `::1` unless it trusts that proxy.

1. In Settings, under Trusted proxies, choose Trust Tailscale serve. This trusts `127.0.0.1` and `::1`. The section then shows one Tailscale serve row with both addresses.
2. Under Spoolman-compatible API, add each printer's tailnet address, such as `100.70.12.9`. Find it in the Tailscale admin console or with `tailscale ip -4` on the printer.
3. Point the printer at `https://prism3d.<tailnet>.ts.net/spoolman`.

A printer can also skip `tailscale serve` and use `http://prism3d:8080/spoolman`, its tailnet name and the proxy's port. Its request then comes straight from its tailnet address, and no proxy needs to be trusted.

Never add `127.0.0.1` or `::1` to the allowlist itself. Every request `tailscale serve` passes on, from any device on the tailnet, would be let in. Settings refuses an allowlist entry that overlaps a trusted proxy.

## Pick printers by name

Instead of typing each printer's tailnet address, let Prism3D read your tailnet's devices.

1. In the Tailscale admin console, make an [API access token](https://tailscale.com/kb/1101/api), or an [OAuth client](https://tailscale.com/kb/1215/oauth-clients) that can only read devices.
2. In Settings, under Tailscale, choose Add a token and paste it. For an OAuth client, give its client ID as well. Prism3D checks it with Tailscale before saving it, and never shows it again.
3. Under Spoolman-compatible API, choose Add from tailnet, then Add beside each printer.

An entry added this way follows its device. Prism3D reads the tailnet every five minutes and whenever Settings opens, and moves the entry if the device's addresses or name change. A device that leaves the tailnet keeps its entry at its last addresses, marked as gone, until you remove it. If a read fails, for example because the token expired, Settings says why and keeps the devices as last read. Remove token forgets the token at once; entries added from the tailnet stay as ordinary entries.

Prism3D asks Tailscale's API only while a token is saved. Putting the workshop on your tailnet, above, needs no token.

## Tailscale on the host instead

If Tailscale runs on the machine rather than in this container, `tailscale serve --bg 8080` reaches Prism3D from Docker's address for the host, such as `172.18.0.1`. Open Settings through your tailnet name: Trusted proxies shows the address the request came from. Add that address as a proxy with Add a proxy.
