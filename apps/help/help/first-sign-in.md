---
id: help.first-sign-in
title: Sign in for the first time
---

Setting up a new installation makes **one Admin**. If you're joining someone else's workshop, ask the Admin for an invite instead. If your profile already exists, [regain access](help:help.regain-access) rather than creating another.

## Find the setup code

Keep access private during setup. Open `/login` at your [final address](help:help.https-address). Look for **Set up this workshop** or **Set up Filament**.

The person running the installation can read the code in the sign-in service's log. Use a private terminal. Run only the line for your product, substituting your Compose project name and complete list of `-f` files, or your Kubernetes namespace and workload name.

```sh
# Compose: workshop, then standalone Filament
docker compose -p workshop -f compose.yaml logs prism3d | grep "Setup code"
docker compose -p inventory -f compose.filament.yaml logs filament | grep "Setup code"
```

```sh
# Helm: release workshop in workshop, or inventory in inventory
kubectl -n workshop logs statefulset/prism3d-workshop -c prism3d | grep "Setup code"
kubectl -n inventory logs deployment/filament-inventory -c filament | grep "Setup code"
```

Use the newest line. Until a profile exists, each start replaces the code. If you lost it, restart the sign-in service when it's safe. Don't share logs, codes or screenshots.

## Create the first profile

1. Enter **Setup code** and **Your name**. Choose **Set up with a passkey** and follow the browser prompt, or use a [configured provider](help:help.sign-in-providers).
2. Check that you can open **Settings → General → People** as Admin. Save a [personal recovery code](help:help.regain-access) and test a fresh sign-in before closing your first session.
3. Turn on [Require sign-in](help:settings.sign-in) before opening access beyond a trusted network. In a signed-out window, check that viewing stock now requires sign-in.

If the code fails, check the installation and newest log entry. Once setup succeeds, restarting won't issue another setup code. If you expected existing profiles but see setup, stop and [check the restored data](help:help.backups) before continuing.

## Invite people and check permissions

An Admin chooses **Create invite code** in **People**. Give it privately to one person. It works once within seven days unless withdrawn. They choose **Have an invite code?** on the sign-in page, enter the code and their name, then join with a passkey or provider. If `/login` takes them straight to a provider, open `/login?stay=1` instead.

- **Guests** can monitor shared cameras, printers and stock when sign-in is off. They can't change inventory or operate printers.
- An invite creates a **Member**. Members can update stock. In a workshop, check which local printers they can operate. An assignment doesn't grant equipment administration or access to someone else's private files.
- **Admins** control access, sign-in policy and shared connections. Keep at least one Admin who can sign in.

In **People**, choose **Change access** for the person. For a Member, check whether access includes future printers. Clear the all-printers option and select none for monitoring without printer controls. Choose **Suspended** to prevent sign-in. **Save access** signs the person out and revokes outstanding codes. Have them sign in again and check their access without sending a printer command.
