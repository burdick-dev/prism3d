---
id: settings.home-assistant
title: Check the Home Assistant connection
---

In **Settings → General → Home Assistant**, an Admin manages one connection for the workshop. The card appears where Home Assistant readings are supported. Filament by Prism3D can use place sensors without a printer connection.

If the installation manages the connection for you, you’ll see its status instead of a setup form. Ask an Admin to check it if readings stop.

## Check the status

| Status | What to do |
| --- | --- |
| Connected | Choose **Test connection** to check the saved connection again. Check individual sensors if a reading is missing. |
| Disconnected | Prism3D is retrying. Choose **Try now** to check immediately. A missing reading is not a zero reading. |
| Not connected | Check the reported problem and the saved address. Choose **Edit connection** to correct the address or replace the token. |

On first setup, enter the address reachable from the machine running Prism3D and a long-lived access token. Use HTTPS to protect the token. **Test and save** checks the connection before storing it. A failed test or **Cancel** leaves an existing connection unchanged.

## Link a sensor

Under **Sensors**, choose **Add sensor**. Find the Home Assistant device, select compatible readings and choose their destination. For example, [match a humidity reading to a filament shelf](help:settings.home-assistant-devices#match-a-reading-to-a-place). Where Printers is installed, you can also [monitor a printer outlet](help:settings.home-assistant-devices#monitor-a-printer-outlet).

> [!WARNING]
> A switch can cut power even during a print. Only link a switch to a dedicated printer outlet. To monitor power without controlling the outlet, select the meter alone.

## Replace or remove the connection

Use **Replace token** at the same address to keep sensor links. Changing the address makes old place readings unavailable, even if you switch back. Unlink and reconnect the sensors to the correct source.

To stop using Home Assistant, unlink the sensors first, then confirm **Remove connection**. This removes the saved address and token from Prism3D, not the devices in Home Assistant.
