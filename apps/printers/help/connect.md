---
id: printers.connect
title: Connect a printer
---

To share a printer with the workshop, connect it over your local network. For a Prusa printer you want to see only in your own profile, use **Prusa Connect** instead.

As an Admin, open **Printers → Add printer** (**+ Add** on a small screen).

## Add a printer on your network

1. Choose the **Printer type** that matches the connection in [Supported printers](help:printers.supported).
2. Enter a **Printer name** you will recognize in the fleet. If you have several machines of the same model, add a **Location** such as *Workshop* or *Office*.
3. Enter the connection details for your type below and choose the **Model**. The model sets the picture on the card. Prism3D reads the temperatures and toolheads from the printer.

### Klipper / Moonraker

Enter Moonraker’s network name or IP address in **Address**. If it uses a port other than `7125`, include the port after a colon.
Enter the **API key** only if Moonraker requires one. Choose **Connect**.

### Prusa

Enter the printer’s PrusaLink address and the **API key** from the printer’s network settings. Choose **Connect**. You do not need a Prusa account for this connection.

### Bambu Lab

Check that **LAN Only** is on at the printer. Enter its network address, **Serial number** and **LAN access code**. Look under **Settings → Device** on the printer for the serial number and in its network settings for the code.

Choose **Check connection**. Prism3D reads status without sending a test command.

- If **Developer Mode is on**, choose **Save printer**.
- If it is off, choose **Continue monitoring only** to see the job without controlling the printer. To use controls, turn on Developer Mode at the printer and choose **Check again**.
- If Prism3D cannot verify Developer Mode, choose **Save for monitoring only** unless you have checked both settings on the printer itself. **I checked Developer Mode** lets you confirm them manually.

## Use Prusa Connect

Your Prusa Connect account is private to your profile. If you do not have **Add printer**, connect your account in **Settings → General → Connected accounts** and choose **Review printers**. Continue at step 2.

1. In **Add printer**, choose **Prusa Connect** under **Printer type**. Choose a saved connection or name a new one and sign in on Prusa’s site.
2. Select the printers you want and choose **Test selected**. If a check fails, make sure the printer is online in Prusa Connect and retry, or continue with the printers that passed.
3. Check the names and locations, then choose **Review**. If a printer matches an existing PrusaLink printer, check which card it will link to. The workshop keeps its local connection and your account stays private.
4. Confirm the additions or links, then choose **Done**.

## Check the connection

[Find your printer](help:printers.fleet) and compare its status with the printer. If a job is running, [check its progress and temperatures](help:printers.monitor). You do not need to start a print to test the connection.

If a local printer does not answer, check that the machine running Prism3D can reach the address you entered. If the printer refuses a key, correct it in the form and try again. A failed check does not add a card.
If you lost the connection to Prism3D while saving, check the fleet before adding the printer again.
