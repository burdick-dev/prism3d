# Make the first profile

A new workshop has no profiles. Until someone makes one, the sign-in page says Set up this workshop and asks for a setup code, which only the person running the deployment can read ([ADR 0004](../adr/0004-oidc-sign-in.md)).

## Before you start

Give the workshop its final address first ([give it an https address](https-address.md)). A passkey works only at the name it was made at, so one made at `localhost` and then moved needs an Add a device code to carry over.

At an address where browsers offer no passkeys, such as `http://192.168.1.20:8080`, setup needs a sign-in provider instead ([list sign-in providers](sign-in-providers.md)). With neither, the page only explains what passkeys need.

## Find the setup code

While no profile exists, Prism3D prints a new setup code in its log every time it starts:

```text
2026-12-16T09:00:00.000000Z  WARN prism3d: No one has signed in yet. Setup code: 7KQM-2RX9-TB4H
```

Read it from the `prism3d` service's log:

```sh
# Compose
docker compose logs prism3d | grep "Setup code"

# Workshop Helm example: release "workshop" in namespace "workshop"
kubectl -n workshop logs statefulset/prism3d-workshop -c prism3d | grep "Setup code"
```

Each start replaces the code, so after a restart only the newest one works. If the line has scrolled out of the log, restart Prism3D for a new one. Once the first profile exists, no code is printed.

## Use it

1. Open the workshop at its address. The sign-in page shows Set up this workshop.
2. Enter the setup code. Letter case and dashes do not matter.
3. Choose the name people here will see.
4. Press Set up with a passkey and let the browser make one, or Set up with one of the providers listed and sign in there.

That makes the first profile an **Admin**, and the code stops working. Admins invite new Members from **Settings → General → People**. Turn on **Require sign-in** in **Settings → General → Sign-in** to close the workshop to signed-out visitors.

Already have profiles? Follow the [upgrade and recovery steps](../development/workshop-permissions.md#bootstrap-and-upgrade). A workshop with several existing profiles needs the deployment maintainer to nominate its first Admin.
