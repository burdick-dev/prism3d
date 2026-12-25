---
id: settings.network
title: Manage network access for Filament
---

An Admin can open **Settings → General → Network** where Filament’s network settings are available. These workshop settings help Prism3D identify devices that use the filament APIs. They do not grant access by themselves. To allow an existing client, [connect it to your spools](help:filament.spoolman-clients). To control who can view the workshop, [require sign-in](help:settings.sign-in).

## Trusted proxies

If devices connect directly, leave the list empty. If requests pass through a reverse proxy, open Settings through that route. **Address seen** shows where this request came from.

1. Check that the address belongs to a proxy you control, not your computer or printer.
2. Choose **Add a proxy**, enter its address and give it a recognizable name.
3. Choose **Add**. Prism3D can now use the forwarded device address for requests through that proxy.

For Tailscale Serve running in the workshop’s Tailscale container, **Trust Tailscale serve** adds both loopback addresses. If it runs on the host instead, check **Address seen** rather than assuming it uses loopback.

> [!WARNING]
> A trusted proxy can claim a request came from any address. Never put the proxy itself on the Spoolman allowlist. That could grant every device behind it access to inventory.

## Tailscale

To pick devices by name in **Settings → Filament → Spoolman-compatible API**, choose **Add a token**. Use a Tailscale access token or OAuth client with permission to read devices only. This does not [join the workshop to your tailnet](help:help.tailscale).

Check the device count and last read time after saving. If a read fails, the list may be out of date. **Replace token** lets you update access. **Remove token** stops updates but leaves previously added addresses on the allowlist. Remove those entries separately to stop allowing them.
