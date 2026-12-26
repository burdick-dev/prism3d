---
id: settings.release-updates
title: Check for a new release
---

Open **Settings → General → Release updates** on a published installation.
Checks are off by default. Only an Admin can turn them on, check or see the result.
For a Home Assistant App, use Home Assistant to manage updates instead.

## Choose when to check

1. Switch on **Check for new releases**, read the privacy notice and choose **Turn on**.
   This saves the setting for this installation. It does not contact GitHub.
2. Choose **Check now**. The server requests the same public release list from GitHub
   for everyone. GitHub sees the server's network address, but not your workshop details,
   credentials, installed product, release channel or version.
3. Review the result and when it was checked. After seven days the result is stale.
   Check again to refresh it. There are no scheduled checks.

If GitHub is unavailable, try again later. A failed check does not mean you are up to
date. Help still works offline. Turning off the setting removes the saved result.

On Workshop or standalone Filament `2026.12.0-alpha.1`, **Check now** can fail
after the GitHub repository move. An old result may still be visible. Compare
the version in **About** with your product's entry on [GitHub Releases](https://github.com/prism3d-app/prism3d/releases).
Only installing a build with the updated checker restores in-app checks.

## Before changing versions

The server compares only your product on its current channel. A release for another
product may skip yours. The full workshop is one installation; do not update the
individual apps inside it separately. **About** still shows your installed build.

Open the new release's notes on GitHub and review its requirements. Checking does
not download software, install it or restart anything. Ask whoever runs your server
to [back up the installation](help:help.backups) and [check compatibility](help:help.upgrades).
If a fresh installation is required, do not point it at the old databases.
