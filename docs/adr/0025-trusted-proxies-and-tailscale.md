# Follow a caller's address back through trusted proxies, and join the tailnet

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-18

## Context and Problem Statement

The Spoolman-compatible API admits a printer by its address ([ADR 0014](0014-spoolman-compatible-api.md)). The filament service reads that address from one header, which the bundled proxy sets to the address the request came from. That is the printer's own address only when the printer reaches the bundled proxy directly.

Many workshops put something in front of Prism3D: another reverse proxy with a certificate, or `tailscale serve` for a tailnet HTTPS name ([the HTTPS guide](https://prism3d.app/docs/help/https-address/)). Then every request seems to come from that proxy. A printer behind it is refused. Listing the proxy's address would admit everyone who can reach the proxy. Docker Desktop and rootless Docker hide the address the same way.

The public filament API ([ADR 0021](0021-public-filament-api.md)) admits a client by its token, not its address. Its clients and their owners still need to know where a client called from, and any later rule about addresses needs the true address too.

How do the two APIs learn the true address of a caller behind a proxy, without trusting a header any caller can write, and how does a workshop on a tailnet let its printers in?

## Decision Drivers

- A caller must not be able to claim another address by sending a header.
- The person running the workshop decides which proxies to trust, in Settings, as with the allowlist.
- A workshop that uses Tailscale should not need a second proxy, or to type 100.x addresses.
- Compose and Helm stay the same service ([ADR 0006](0006-helm-and-compose.md)).
- The browser app's sign-in does not change: it relies on the workshop's address and on passkeys, not on the caller's address.

## Considered Options

- A trusted-proxy setting in the filament service, which follows `X-Forwarded-For` back through the proxies it names
- Caddy's own `trusted_proxies` and its `{client_ip}`
- The PROXY protocol from the outer proxy
- Keep the address the bundled proxy saw, and tell people to point printers at it directly

For Tailscale, three parts were considered, and all three are chosen: joining the tailnet, trusting `tailscale serve`, and picking tailnet devices for the allowlist.

## Decision Outcome

Chosen option: "A trusted-proxy setting in the filament service, which follows `X-Forwarded-For` back through the proxies it names", with all three Tailscale parts. It works behind any proxy that sends `X-Forwarded-For`, which `tailscale serve`, Caddy, nginx and Traefik all do, and it keeps the decision in Settings beside the allowlist.

**Which address a request came from:**
- The bundled proxy sets two headers on every request it passes to the filament service: `X-Prism3D-Client-Address`, the address the request came from, as now, and `X-Prism3D-Forwarded-For`, the `X-Forwarded-For` the request arrived with, unchanged. Each replaces any header of that name the caller sent. The filament service reads no other forwarding header.
- The filament service keeps a list of trusted proxies as its own setting ([ADR 0011](0011-settings.md)): addresses and CIDR ranges, each with a name. It starts empty, so nothing changes until someone adds one.
- The caller's address is found by starting from `X-Prism3D-Client-Address`. While that address is a trusted proxy and `X-Prism3D-Forwarded-For` has an entry left, the address becomes its last entry, which is removed. The first address that is not a trusted proxy is the caller. An entry that is not an address ends the walk, and the request has no caller address.
- A trusted proxy and an allowlist entry may not overlap. Settings refuses either one when it would, and names the one in the way, as the allowlist already does between its own entries. Otherwise everyone who reaches the proxy would be admitted.
- An IPv4 address written as IPv6 is read as IPv4 here too.

**Where the address is used:**
- The Spoolman-compatible API admits a request or websocket by the caller's address, found this way.
- The public API notes the caller's address on its client with each request, and Settings shows it beside the client's last request. The token still decides what the client may do.
- Nothing else uses it. Sign-in, the browser app and the other services are unchanged.

**Tailscale: joining the tailnet:**
- Compose has an optional `tailscale` service, and Helm an optional sidecar. Each runs Tailscale's own image with an auth key from a secret, a hostname, and its state on a volume.
- The bundled proxy shares that container's network, so a device on the tailnet reaches it with its own tailnet address. No proxy has to be trusted for that.
- The same container can run `tailscale serve` to give the workshop its tailnet HTTPS name.
- The auth key is never committed, and never stored by Prism3D.

**Tailscale: trusting `tailscale serve`:**
- `tailscale serve` connects to the bundled proxy from the loopback address when it runs in the shared network, and sends the device's tailnet address in `X-Forwarded-For`.
- Settings offers a "Tailscale serve" entry for the trusted proxies, which adds `127.0.0.1` and `::1`, named for it.
- When Tailscale runs on the host rather than in the shared network, `tailscale serve` reaches the bundled proxy from Docker's address for the host. Settings shows the address the current request came from, so that address can be trusted by hand.
- The `Tailscale-User-*` headers `tailscale serve` adds are not read: these APIs admit devices, not people.

**Tailscale: picking tailnet devices:**
- Settings can keep a Tailscale API access token, or an OAuth client, that can read the tailnet's devices. The filament service keeps it as a secret setting, never shows it again once saved, and asks Tailscale's API only while one is saved.
- With one saved, the allowlist offers the tailnet's devices by name. An entry added from a device follows that device: its addresses are read again every five minutes and when Settings opens. A device that leaves the tailnet keeps its entry with its last addresses, marked as gone, until someone removes it.

### Consequences

- Good, because a workshop behind a proxy or on a tailnet can let printers in by their own addresses.
- Good, because a caller can't claim another address: only the hops past a trusted proxy are read, and the bundled proxy writes both headers itself.
- Good, because a workshop on a tailnet needs no outer proxy at all.
- Good, because the public API's clients show where they called from.
- Bad, because a wrongly trusted proxy, or one that passes on a caller's own `X-Forwarded-For` unchecked, lets any caller who reaches it claim an address. Settings explains this beside the list.
- Bad, because picking devices sends requests to Tailscale's API and keeps a Tailscale credential in the filament service.
- Bad, because the Tailscale container is another moving part, although it is optional.

### Confirmation

- Tests drive the walk with forged and missing headers: a forwarded address is used only past a trusted proxy, a malformed hop ends it, and a request straight from a caller ignores any `X-Forwarded-For` it sent.
- Tests refuse a trusted proxy that overlaps an allowlist entry, and the reverse.
- The Spoolman access tests and the public API's tests run through a trusted proxy as well as directly.
- The Compose file's `tailscale` service and the Helm sidecar are off unless asked for, and neither holds a key.
- The device list is tested against recorded answers from Tailscale's API, never the live API.

## Pros and Cons of the Options

### A trusted-proxy setting in the filament service

- Good, because it is set in Settings and takes effect at once.
- Good, because it works for Compose and Helm alike, since the bundled proxy only passes headers on.
- Bad, because the filament service reads one more header, and the walk has to be right.

### Caddy's own `trusted_proxies` and `{client_ip}`

- Good, because Caddy does the walk.
- Bad, because the list lives in the Caddyfile or the environment, so a change needs a restart, and Settings can't show or change it.
- Bad, because Helm installs that bring their own ingress would need it set again there.

### The PROXY protocol

- Good, because it carries the address without headers.
- Bad, because `tailscale serve` and many home proxies don't send it.

### Keep the address the bundled proxy saw

- Good, because there is nothing to get wrong.
- Bad, because a workshop behind a proxy or `tailscale serve` can't use the Spoolman-compatible API from those printers at all.

## More Information

- [ADR 0014](0014-spoolman-compatible-api.md) is changed in place to follow the address through trusted proxies.
- [The Spoolman clients guide](https://prism3d.app/docs/filament/spoolman-clients/) explains when to trust a proxy.
- Tailscale: [`tailscale serve`](https://tailscale.com/kb/1312/serve), [Docker](https://tailscale.com/kb/1282/docker), [the devices API](https://tailscale.com/api#tag/devices).

## Amendments

None.
