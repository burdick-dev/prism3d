# Connect Moonraker, OctoPrint or Home Assistant to your spools

Prism3D answers at `/spoolman` as if it were a [Spoolman](https://github.com/Donkie/Spoolman) server, so Moonraker, OctoPrint-Spoolman and Home Assistant can list your spools, pick one, take off the filament a print used, and change a spool as you would ([ADR 0014](../adr/0014-spoolman-compatible-api.md)). There is no Spoolman server to run, and the spools stay in Prism3D.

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

Moonraker adds `/api` itself. It reports the filament used every `sync_rate` seconds, but only while it is connected.

Mainsail and Fluidd show the spools through Moonraker, so they need nothing of their own. Fluidd's live updates come straight from the browser, which `/spoolman` never answers, so Fluidd shows a change when it next reads the spools. Their links to the Spoolman server open `/spoolman` in the browser, which is refused: open the spool in Prism3D instead.

Leave `[spoolman]` off on a printer whose filament Prism3D already records from its own jobs, such as a Snapmaker U1. Otherwise the same filament would be taken off twice.

## OctoPrint-Spoolman

In the plugin's settings, set the Spoolman URL to the server address you copied. The plugin adds `/api/v1` itself.

The plugin gives up on an answer after one second and sends the same use again. Nothing in the request tells a repeat apart, so on a slow connection a use can be taken off twice. Weigh the spool in Prism3D to correct it.

## Home Assistant

Install the Spoolman integration ([`Disane87/spoolman-homeassistant`](https://github.com/Disane87/spoolman-homeassistant)) and give it the server address you copied; it adds `/api/v1` itself. Add Home Assistant's address to the allowlist, not your network's.

It shows a sensor for each spool and filament, with the spool's code as its `code`. Its location picker lists your places by name, and picking one moves the spool. Its `patch_spool` action changes a spool as described below, and `use_spool_filament` takes filament off one.

## What a client can see and change

- Every spool that is not used up, with its filament and brand, and the used-up ones when asked. Prism3D numbers each filament and brand the first time a client sees it.
- A spool without a diameter or density isn't shown: a length can't be weighed without both. Add them to the spool in Prism3D.
- A client can take filament off a spool, weigh it, and change it as you would in Prism3D: move it to one of your places by name, set what is left, edit its weights, price, lot and comment, mark it used up, or bring it back with what is left. It can add a spool like one it sees, link an NFC tag, and delete a spool added by mistake. It can't change a spool's filament, a filament or a brand: change those on the spool in Prism3D.
- A price is kept in the spool's own currency. Prism3D tells clients no currency is set, so they show Spoolman's default; give the price in Prism3D once and clients can change it after.
- A client can't take filament off a used-up spool, or put any back except by weighing it. A spool with prints, drying or usage recorded can't be deleted: mark it used up instead.
- Each change goes into the spool's history. A use names the address entry that sent it.
