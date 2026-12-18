# Connect Moonraker or OctoPrint to your spools

Prism3D answers at `/spoolman` as if it were a [Spoolman](https://github.com/Donkie/Spoolman) server, so Moonraker and OctoPrint-Spoolman can list your spools, pick one, and take off the filament a print used ([ADR 0014](../adr/0014-spoolman-compatible-api.md)). There is no Spoolman server to run, and the spools stay in Prism3D.

These programs can't sign in. Only the addresses you list in Settings can reach `/spoolman`, and a browser never can.

## Let the printer in

1. In Settings, under Spoolman-compatible API, choose Add an address.
2. Enter the printer's address, such as `192.168.1.42`, or a range such as `192.168.1.0/24`, and what it is, such as `Voron 2.4 · Moonraker`.
3. Copy the Spoolman server address shown there.

Each entry shows when it last made a request, so you can see that a printer got through. Taking an entry off the list refuses its next request, and closes its open connection within a minute.

## The address the printer uses

Prism3D admits a request by the address its own proxy saw it come from. Point the printer straight at Prism3D, on the port it publishes, such as `http://192.168.1.20:8080/spoolman`, even when people open the workshop at another address.

If the printer has to reach Prism3D through another reverse proxy or `tailscale serve`, add that proxy under Settings, Trusted proxies. Settings shows the address your own request came from, which is the proxy's when you open the workshop through it. Prism3D then follows each request back through the proxy to the printer, and the allowlist names the printer, not the proxy. Never put the proxy's address, or `127.0.0.1`, on the allowlist instead: every request it passes on, from anyone, would then be let in. Settings refuses an allowlist entry that overlaps a trusted proxy. For `tailscale serve` in Prism3D's Tailscale container, Trust Tailscale serve adds the right addresses ([put the workshop on your tailnet](tailscale.md)).

Docker Desktop and rootless Docker replace the address a request came from with their own, so Prism3D can't tell printers apart there. Run Prism3D on Docker Engine on Linux for this. If a listed printer is refused, check which address its requests arrive from.

## Moonraker

In `moonraker.conf`, with the server address you copied:

```ini
[spoolman]
server: http://192.168.1.20:8080/spoolman
sync_rate: 5
```

Moonraker adds `/api` itself. It reports the filament used every `sync_rate` seconds, but only while it is connected; Mainsail and Fluidd then show the spools through Moonraker.

Leave `[spoolman]` off on a printer whose filament Prism3D already records from its own jobs, such as a Snapmaker U1. Otherwise the same filament would be taken off twice.

## OctoPrint-Spoolman

In the plugin's settings, set the Spoolman URL to the server address you copied. The plugin adds `/api/v1` itself.

The plugin gives up on an answer after one second and sends the same use again. Nothing in the request tells a repeat apart, so on a slow connection a use can be taken off twice. Weigh the spool in Prism3D to correct it.

## What a printer can see and change

- Every spool that is not used up, with its filament and brand. Prism3D numbers each filament and brand the first time a printer sees it.
- A spool without a diameter or density isn't shown: a length can't be weighed without both. Add them to the spool in Prism3D.
- A printer can only take filament off a spool. It can't take filament off a used-up spool, or put any back. Each use goes into the spool's history, with the address entry that sent it.
