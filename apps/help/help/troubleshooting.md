---
id: help.troubleshooting
title: Troubleshooting and reporting a problem
---

If you lost the connection after sending a printer command, check the machine itself before doing anything else. Don’t send the command again just because the screen hasn’t changed.

## I can’t sign in

Check that you opened the right workshop. If you lost your device, follow [Regain access](help:help.regain-access) before asking for another invite. A new profile won’t restore your old one.

If you can sign in but [a saved project is missing](help:projects.find-project#if-a-project-is-missing), check which profile you used to save it.

## I saved a spool but can’t find it

Before adding another spool, check **My spools** rather than **Catalog**. If you still have the spool page open, note its code and [search your inventory](help:filament.find-spool) for that code. Two rolls of the same color can have different codes.

## A printer has disappeared

1. In **Printers**, enter part of its name or model in **Find a printer**. Search looks beyond the current group and status.
2. If the card appears, clear the search and choose **All printers**. Turn off **Hide offline** to keep offline machines in view.
3. If the printer is [offline](help:printers.fleet#check-an-offline-printer), treat its readings as old. Check the printer’s display rather than starting a test print.

## Moonraker refused the API key

A refused key in **Add printer** leaves the form open without adding a card. As an Admin, check the address against the intended printer before entering a key. Check the connection type in [Supported printers](help:printers.supported), which also lists the models tested with simulators.

Correct the **API key** in the form and choose **Connect**. Look for the card under the name you entered. If you lost the connection while saving, search the fleet before [adding the printer](help:printers.connect) again.

## Help won’t load

If one group of pages fails to load, choose **Try again** in that group. When its titles return, open the page you need. If a bookmark points to a missing page instead, search for the topic in Help.

Help in the app matches the installed version. The [public release notes](site:docs/release-notes) may describe a different version.

## Report a problem

If the problem persists, prepare a public report. Complete the three required fields in the **Bug** form:

- **Steps to reproduce**: Give the shortest steps that led to the problem, what you expected and what happened instead. Include which checks helped or failed.
- **Prism3D version**: Give the release, build, or commit you tested.
- **Environment**: Include the install method, affected app, and relevant details such as the browser or printer model and connection type. Leave out printer names and serial numbers.

> [!WARNING]
> Keep access codes, keys, tokens, passwords, private addresses and personal details out of the report. Don’t attach workshop data, raw logs or unredacted screenshots.

Open the [GitHub issue chooser](https://github.com/prism3d-app/prism3d/issues/new/choose) and select **Bug**.
