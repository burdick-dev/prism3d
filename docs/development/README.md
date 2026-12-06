# Development

[`burdick-dev/prism3d`](https://github.com/burdick-dev/prism3d) `main` is the source. Branch from `origin/main` and open a pull request. `main` requires that pull request and a passing `scripts` check. It rejects a direct push, a force-push, and deletion. A second approving review is not required.

The workspace members are `crates/prism3d` and `crates/filament`. The workshop screen is the React app in `web/`. A printer-protocol crate waits for its own issue. The checks are in [testing](testing.md).

## Workshop screen

From `web/`, `bun install`, `bun test`, and `bun run build`. The service serves `web/dist` at `/`, `/login`, and `/settings` when that build exists. `PRISM3D_WEB_ROOT` selects that directory. Without it, a build next to the crate is used. `bun run dev` proxies `/api`, `/login/start`, `/login/callback`, and `/logout` to the service on port 8080. Without a build, `/` and `/login` stay the plain pages, and `/settings` is only a placeholder.

## Walkthrough

`docker compose up --build` starts a disposable Postgres and one printer service at <http://127.0.0.1:8080>. No environment file is required. The same container serves Mock Service Worker handlers at `http://127.0.0.1:9090`: an identity issuer, so sign-in completes, and Moonraker, so a printer address of `127.0.0.1:9090` with the token `sandbox-token` connects. `docker compose down -v` deletes the database. This sandbox is not the Postgres behind `cargo test`, and it does not run Helm, the filament service, object storage, or a collector.

`e2e/run.sh` starts that stack, runs the Playwright scenarios, and removes it. The scenarios are a person signing in and a person adding a printer. Add the next scenario beside those as the product grows.

## Authority

Reading and editing this checkout is not permission to contact a live printer, Home Assistant, RustFS, CloudNativePG, or the Aurora cluster. Those actions need an explicit target and an explicit yes.

Do not commit credentials, access codes, tokens, or a dump of a private workshop. Do not copy PrintBuddy or Bambuddy source into this tree. Use those programs to learn behavior, then write Prism3D's own code. The license is the [GNU AGPL v3 or later](../../LICENSE), recorded in [ADR 0002](../adr/0002-agpl.md).

## Decisions

A decision that constrains later code becomes an [ADR](../adr/README.md). A rule about what a person sees or does in the workshop goes in [design mandates](../design/README.md). Neither file is a backlog. The backlog is the GitHub Project.

This repository does not use BMad.
