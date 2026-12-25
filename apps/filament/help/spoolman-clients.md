---
id: filament.spoolman-clients
title: Connect Spoolman clients to your spools
---

Your existing Spoolman client can use Prism3D's inventory without a separate Spoolman server. Before switching, [find a spool](help:filament.find-spool) in **My spools** and note its material, place and remaining weight. You can check the connection without printing or changing stock.

## Give the client access

There are two addresses. **Allow the computer running the client** in Prism3D. **Give the client the address of Prism3D**.

> [!WARNING]
> Anything at an allowed address can read and change inventory without signing in, including moving spools, changing weights and deleting eligible spools. Allow only individual trusted hosts, not a whole network, a shared gateway or a reverse proxy. Keep this connection on a private network.

1. As a workshop Admin, open **Settings → Filament → Spoolman-compatible API → Add an address**.
2. Enter the client computer's IP address, for example `192.168.1.42`. Under **What it is**, give it a recognizable name such as `Bench printer`. Choose **Add**. Repeat for each host.
3. Copy **Spoolman server**. The address ends in `/spoolman`, for example `https://workshop.example/spoolman`. Use the name and published port the client can reach. If you opened Settings at `localhost`, that name would point the client at itself.

Don't append `/api` or `/api/v1`. All three clients do that for you. Don't supply a Prism3D password or an API key. A browser can't test the connection: even **Open Spoolman** in a client isn't a link to **My spools**.

If the client uses [Tailscale Serve](help:help.tailscale#let-a-spoolman-client-through), set up proxy trust before testing.

## Moonraker

Use only one source for filament use. If Prism3D already records the printer's jobs and filament use, as on a Snapmaker U1, leave Moonraker's Spoolman reporting off or the job can count twice.

On the Moonraker host, add or update this section in `moonraker.conf`. Replace the example address with your Spoolman server address.

```ini
[spoolman]
server: https://workshop.example/spoolman
sync_rate: 5
```

Save and restart Moonraker between jobs. Open the spool picker in Mainsail or Fluidd. Match your spool by place and weight, then select the one actually loaded. Check that it appears as the active spool.

If the list works but usage doesn't update, check that the proxy passes WebSocket connections. With these settings, Moonraker reports use every five seconds while connected. Fluidd's live browser updates are blocked; reopen the picker for a fresh list.

## OctoPrint

1. In OctoPrint Settings, open the **Spoolman** plugin from OctoPrint-Spoolman. Paste the address into **Spoolman instance URL**, not **Spoolman Web interface URL**. Leave API key authentication off and save.
2. In the Spoolman sidebar, choose **Refresh**, then **Select spool** or **Change Spool** for each tool. Match the loaded spool. Check the material and remaining weight beside that tool.
3. If the connection fails, check the address from the OctoPrint host. For a certificate error, give the plugin the trusted certificate chain rather than turning verification off. Save and refresh again.

The plugin reports use when a job pauses or ends. A timeout can cause a retry even if Prism3D already deducted the filament. Check the spool's history before recording any more use. If the weight is wrong, a Member or Admin can [weigh the spool and correct it](help:filament.weight#update-the-weight).

## Home Assistant

To show inventory in Home Assistant, allow the **Home Assistant host**. This is separate from [bringing sensor readings into Prism3D](help:settings.home-assistant-devices).

1. Install the **Spoolman** custom integration by Disane87 through HACS and restart Home Assistant. In **Settings → Devices & services**, choose **Add integration → Spoolman**. For an existing connection, open its options instead.
2. Enter the full address, including `https://` or `http://`, in **Spoolman URL** and submit. Leave the Klipper URL blank.
3. Open a spool sensor and match its `code` and remaining weight to **My spools**. Updates are periodic, every 15 minutes by default. If setup fails, check the host's access, correct the URL and submit again. If an old spool is missing, check **Show archived spools**.

The location picker moves the spool in Prism3D. Check who can use the integration and its automations before enabling actions that change stock.

## If a client is refused

Reload **Spoolman-compatible API** and look for the **last request** beside the client's name. If there's no request yet or you see `403`, check which address reaches Prism3D. A printer's controller, an OctoPrint host and the laptop running your browser may all have different addresses.

- If the client changed addresses, remove the obsolete entry and allow the new one. Retry from the client, then check the entry again.
- If traffic passes through another reverse proxy, ask the Admin to check [Trusted proxies](help:settings.network#trusted-proxies) under **Settings → General → Network**. Trust only a proxy you control that forwards the real client address. Never allow the proxy or `127.0.0.1` in place of the client. If Docker Desktop or rootless Docker hides the caller, use a network setup that preserves individual addresses, such as Docker Engine on Linux.
- If other spools appear, check whether yours is used up or missing a **Diameter** or **Density**. Both measurements are needed to convert length to weight. Correct the spool in Prism3D and refresh the list.

To stop access, [remove the address](help:filament.spoolman-access#check-or-remove-an-entry) and confirm. Prism3D refuses the next request and closes an existing connection within a minute.
