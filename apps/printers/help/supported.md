---
id: printers.supported
title: Supported printers
---

Choose the connection your printer offers. The controls and sensors you see depend on what the printer reports.

| Connection | What to choose in Add printer |
| --- | --- |
| Bambu Lab | X1 Carbon, X1, X1E, P1S, P1P, P2S, A1, A1 mini, H2D, H2D Pro, H2S, H2C, H3C |
| Klipper through [Moonraker](help:printers.connect#klipper-moonraker) | Choose **Snapmaker U1** or **Other Moonraker printer**. Prism3D must be able to reach Moonraker on your network. |
| PrusaLink | For a shared printer on your local network, choose CORE One, CORE One L, MK4S, MK4, MINI+ or XL. |
| [Prusa Connect](help:printers.connect#use-prusa-connect) | Sign in to your Prusa account and select a printer for your profile. A printer connected only through Prusa Connect shows status snapshots, not controls. |

For a Voron 2.4 or Sovol SV08 running Klipper with Moonraker, choose **Other Moonraker printer**. These are examples of the generic connection, not separately tested models.

Once you know which connection to use, [connect the printer](help:printers.connect).

## What has been tested

Automated tests use simulated printers, not physical machines. They check that the [fleet](help:printers.fleet) can show a running job and temperatures for a Bambu Lab X1 Carbon, a Snapmaker U1 and a Prusa CORE One.

A successful connection doesn’t always mean you can control a printer. For example, a Bambu Lab printer can allow monitoring only.
