---
id: filament.spoolman-access
title: Manage Spoolman access
---

An Admin manages **Settings → Filament → Spoolman-compatible API** for the whole workshop. The list controls which devices can use Filament as a Spoolman server. An empty list allows none. This is separate from human sign-in and [Filament API clients](help:filament.api-clients).

## Allow one device

Use **Add an address** for the machine running the client, not the Filament server. To find the right address and check the connection, follow [Connect Spoolman clients to your spools](help:filament.spoolman-clients).

> [!WARNING]
> Programs at an allowed address can change inventory without signing in. Prefer one trusted host over an address range. Never allow the address of a shared proxy or router to get around a refused connection.

If **Add from tailnet** is available, [choose the device by name](help:settings.network#tailscale) instead of typing its address. Its entry follows the device’s tailnet addresses. If the device leaves the tailnet, its last addresses stay allowed until you remove the entry.

## Check or remove an entry

Use the client to read your spools, then check the last request on its row. Opening the server address in a browser is not a connection test. If the list could not refresh, reload Settings before relying on it. If you see no activity, [check which address reaches Prism3D](help:filament.spoolman-clients#if-a-client-is-refused).

Choose **Remove** beside the name, check the addresses and confirm. For a tailnet device this removes the grouped addresses and stops following the device. If a printer relied on this entry to report filament use, [check the spool weight](help:filament.weight) before assuming the next print was counted.
