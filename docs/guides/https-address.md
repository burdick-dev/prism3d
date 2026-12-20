# Give the workshop an https address

Browsers offer passkeys only at an https address with a domain name, or at `localhost`. A workshop opened at a bare address such as `http://192.168.1.20:8080` cannot require sign-in: Settings shows Require sign-in but will not turn it on there ([ADR 0004](../adr/0004-oidc-sign-in.md)).

Prism3D does not make or install certificates. Put something in front of it that has one, then tell Prism3D the address.

## Tell Prism3D its address

Set `PRISM3D_PUBLIC_URL` to the https origin people will open, with no path: `https://workshop.example.com`. Prism3D checks it at start and refuses anything else, except `http` at `localhost`. Passkeys belong to that domain name, and providers send people back to `<PRISM3D_PUBLIC_URL>/login/callback`.

## A reverse proxy with a certificate

Any reverse proxy that serves a certificate browsers trust works. With [Caddy](https://caddyserver.com/docs/automatic-https), a name that resolves to the proxy is enough for it to fetch a certificate on its own:

```caddyfile
workshop.example.com {
	reverse_proxy 192.168.1.20:8080
}
```

A name that only resolves on your network cannot be checked by a certificate authority over the web. Use the proxy's DNS challenge for it instead, which proves you own the domain through its DNS provider.

## A Tailscale HTTPS name

On a [tailnet](https://tailscale.com/kb/1153/enabling-https) with MagicDNS and HTTPS certificates turned on, the machine running Prism3D can serve it at its tailnet name:

```sh
tailscale serve --bg 8080
```

The workshop then answers at `https://<machine>.<tailnet>.ts.net`, to devices on the tailnet only. Set `PRISM3D_PUBLIC_URL` to that address.

Prism3D can also run Tailscale in a container of its own, with its own tailnet name. [Put the workshop on your tailnet](tailscale.md) covers that, and letting printers on the tailnet use the spools.

## Then turn sign-in on

A workshop that has no profile yet needs no moving: restart it with the new address and [make the first profile](first-sign-in.md) there. Otherwise, a passkey works only at the name it was made at. Prepare the transfer **before** changing the address. Do not combine an address change with the [permissions upgrade](../development/workshop-permissions.md#bootstrap-and-upgrade), which withdraws outstanding codes.

1. Have each person sign in at the old address and make an **Add a device** code in **Settings → General → People** within five minutes. The codes last ten minutes. Keep a working provider or a way to restore the old address in case time runs out.
2. Restart Prism3D with the new `PRISM3D_PUBLIC_URL`.
3. Each person enters their code under **Adding a device?** at the new address. A previously saved [personal recovery code](../development/workshop-permissions.md#recovery) works there too, but replaces all previous passkeys. Nobody else can make a recovery code for you.
4. At the new address, in Settings, turn on Require sign-in.

Keep the old address answering until everyone has a passkey at the new one.
