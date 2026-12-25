---
id: settings.home-assistant-devices
title: Bring Home Assistant readings into Prism3D
---

Use an existing Home Assistant device to check a dryer's power or a cabinet's humidity from **Filament → Places**. With Printers installed, you can also monitor a printer outlet. To go the other way and show your inventory in Home Assistant, [connect the Spoolman integration](help:filament.spoolman-clients#home-assistant) instead.

## Connect the workshop

A Prism3D **Admin** sets up the connection and chooses devices. Linked readings can be seen by people who can view that place or printer, including Guests in an open workshop. Connecting a sensor doesn't change who can sign in.

1. In Home Assistant, use an account with only the access you need. Check that it can see the device and read the measurement. In the account's profile, open **Security → Long-lived access tokens** and create a token for this workshop.
2. In Prism3D, open **Settings → General → Home Assistant**. Enter the base URL the Prism3D server can reach, for example `https://homeassistant.example`, and paste the token into **Access token**. HTTP sends the token unencrypted. Use trusted HTTPS across networks.
3. Choose **Test and save**. Look for **Connected** and the check time. This verifies the connection, not a particular sensor. The saved token isn't displayed again. Protect the server database and backups.

If you see only a [connection status](help:settings.home-assistant#check-the-status) instead of a form, don't create a new token. Check whether the installation manages the connection for you.

## Match a reading to a place

1. Check that the destination exists in **Places** or [add a storage place](help:filament.places#add-a-storage-place). Under **Home Assistant → Sensors**, choose **Add sensor**, then **Place sensor** if there's a choice.
2. Search for the device and check its area. Choose the place under **Link to place**. Pick the matching readings by name, value and unit.
3. Choose **Add sensor** to save. Compare the reading in **Places** with Home Assistant. An unavailable measurement is not zero.

Use **Humidity** and **Temperature** for storage. For a dryer, you can also link **Live power** in watts and **Cumulative energy** in kilowatt-hours. Choose a running energy total, not the last interval. You can add another device for a different reading, but each place can use only one source per reading. Linking a meter doesn't switch the dryer on or start a drying session.

## Monitor a printer outlet

Choose **Add sensor → Power meter / smart plug**, select the device and **Link to printer**. For monitoring alone, select **Live power** and leave **Plug state** at **None**. Save with **Add sensor**. Compare the watts on the printer card with Home Assistant without operating the switch.

> [!WARNING]
> Selecting a switch for **Plug state** lets an Admin cut power at the outlet, even during a print or cooling. Use only a dedicated outlet and check what is plugged in. This is not a graceful shutdown or an emergency stop.

Only an Admin can operate the switch. A switch linked to multiple printers is read-only. After a command, check the new reading rather than assuming the outlet changed.

## Restore missing readings

- **Disconnected:** Prism3D keeps retrying. Check the server address, certificate and whether the proxy permits WebSockets. Choose **Try now** after restoring access.
- **Not connected:** Check the saved address. For a refused token, use **Edit connection → Replace token**, then **Test and save**. Revoke the retired token in Home Assistant after a successful check.
- **Connected but no reading:** Check the device in Home Assistant, its permissions and the kind of reading. Retry discovery. Use **Edit** on the saved link to replace a missing reading on the same device. If another Admin changed the link, reopen it and check their changes before saving.
- **New server or device:** Remove the old links and select devices again. Changing the address can leave place sensors unavailable even if you switch back. If replacing Home Assistant at the same address, don't assume a matching name still refers to the same outlet.

When you [remove the connection](help:settings.home-assistant#replace-or-remove-the-connection), revoke the workshop's token separately in Home Assistant.
