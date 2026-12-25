---
id: help.regain-access
title: Regain access to your workshop
---

Check that you're at the right installation and using the original account. Try another device with your passkey, or a provider you already used for this profile. An invite creates a new profile; it won't bring back your old one.

## While you can still sign in

Within five minutes of signing in, open **Settings → General**. Find your name in **People** as an Admin, or open **My devices** as a Member. Only you can make these codes. Each is shown once.

- **Add a device** gives you ten minutes to enroll another passkey. It leaves the old keys working.
- **Recovery code** gives you a personal, single-use backup. Store it offline somewhere you can reach without this device. Making a new one replaces the old one.

## Replace a lost passkey

On the new device, open `/login` and choose **Adding a device?**. Enter your code in **Device or recovery code**, choose **Add a passkey** and finish the browser prompt.

A personal recovery code replaces **all** previous passkeys and ends your other sessions. Save a new recovery code. If you used a device code instead, check the spare key works and **Remove** the lost key from your passkey list.

If refused, check that the code hasn't been used or revoked. A change of access can invalidate codes. Ask an Admin to check for suspension. An Admin can't make you a personal recovery code or take over your profile.

## When no Admin can sign in

Only the person running the deployment should do this. First fix the [HTTPS address](help:help.https-address) if passkeys aren't available, or restore a [sign-in provider](help:help.sign-in-providers). For an empty installation use [first sign-in](help:help.first-sign-in) instead.

In a private terminal in the existing, initialized sign-in container, run **one** command:

```sh
# Workshop: prism3d container
prism3d permissions recover-admin

# Standalone Filament: filament container
filament-service permissions recover-admin
```

Use Compose `exec` with your original project and files, or `kubectl exec` with your namespace, pod and container. Don't start another server. Keep the output private and don't record it.

Within ten minutes, open `/login?stay=1` to stay on the sign-in page even with a single provider. Choose **Have an invite code?** and enter the code and a new name. Join with a new passkey or a provider account not already linked. The code works once; running the command again replaces it.

This creates a **new Admin**. It doesn't reset setup, transfer private data or revoke existing access. Review profiles and permissions in **People**, secure the new profile and test signing in again.
