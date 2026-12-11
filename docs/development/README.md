# Development

[`burdick-dev/prism3d`](https://github.com/burdick-dev/prism3d) `main` is the source. Branch from `origin/main` and open a pull request. `main` requires that pull request and passing `scripts`, `rust`, `web`, and `lint` checks. It rejects a direct push, a force-push, and deletion. A second approving review is not required.

The workspace members are `crates/prism3d`, `crates/filament-service`, `crates/filament`, and `crates/test-support`, the disposable Postgres the integration tests share. The filament service keeps its own migrations and history table ([ADR 0015](../adr/0015-filament-service-process.md)). The workshop screen is the React app in `web/`. A printer-protocol crate waits for its own issue. The checks are in [testing](testing.md), and the layout rules and size limits are in [code structure](code-structure.md).

From the repository root, `bun install` once, then `bun run check` lints and checks formatting for the web app and behavioral tests, and `bun run fix` applies the safe fixes. `scripts/size-budget.sh` checks file sizes.

## Workshop screen

From `web/`, `bun install`, `bun test`, and `bun run build`. The service serves `web/dist` at `/`, `/login`, and `/settings` when that build exists. `PRISM3D_WEB_ROOT` selects that directory. Without it, a build next to the crate is used. `bun run dev` proxies `/api`, `/login/start`, `/login/callback`, and `/logout` to the service on port 8080. Without a build, `/` lists printers but cannot add one, `/login` is a plain page, and `/settings` is only a placeholder. The printer API accepts JSON only, so a form on another site cannot add or change a printer.

Filament details come from the [Open Filament Database](https://openfilamentdatabase.org) (MIT). The image build downloads it and runs `scripts/filaments.ts`, which keeps only what the details show and writes `filaments.json` with the dataset's licence to `/usr/share/prism3d/`. `PRISM3D_FILAMENTS` points the service at another copy. Without one, which is usual in development, the details show only what the printer reports. To try it locally, run `bun scripts/filaments.ts /tmp/filaments`, then `export PRISM3D_FILAMENTS=/tmp/filaments/filaments.json` before starting the service.

The filament catalogue is the whole of that same download. The filament image unpacks it to `/usr/share/filament/catalogue.json`, with its licence beside it, and the filament service reads it once at startup and answers from memory. `GET /api/filament/catalogue` gives the counts, the material and brand filters, and the credit. `GET /api/filament/catalogue/filaments` takes `q`, `material`, `brand`, `colour`, `trait`, `offset` and `limit` and returns a page of cards. `GET /api/filament/catalogue/filaments/{id}` returns one filament with its colours, print settings, sizes and store links. Every answer carries the database's credit, which the app shows wherever it shows catalogue data. `FILAMENT_CATALOGUE` points the service at another copy. Without one the catalogue is empty and the service still starts, and a copy it cannot read stops startup. To try it locally, download `https://api.openfilamentdatabase.org/json/all.json.gz`, unpack it, and set `FILAMENT_CATALOGUE` to the file.

Spools are added from a catalogue colour. `POST /api/filament/spools` takes `colour_id`, `count` (1 to 50, default 1), `starting_weight_grams`, `bought_as` (`spool`, `cardboard` or `refill`), and optionally `empty_spool_weight_grams`, `place_id`, `price` with `currency`, `seller`, `bought_on`, `lot` and `nfc_tag`. It answers 201 with each new spool's id and number, 422 with an `error` the app can show when the form breaks a rule, and 409 when the NFC tag is already on another spool. Numbers run on from the highest ever given and are never reused. `GET /api/filament/spools/next-number` gives the number the next spool will get. A refill has no spool of its own, so it takes no empty-spool weight. Catalogue cards and the filament page count the spools you own, and `owned=true` keeps only filaments you own. The rules are in `crates/filament/src/spool.rs`, and the tables in `crates/filament-service/migrations/`. `prism3d`'s first migration created the spool tables, so the filament service refuses to start until they exist; Compose starts it after `prism3d`.

## Walkthrough

`docker compose up --build` starts a disposable Postgres, the printer service, the filament service, and the proxy in front of them at <http://127.0.0.1:8080>. Only the proxy's port is published. It sends `/filament`, `/api/filament/`, and `/spoolman/` to the filament service and everything else to the printer service. For the first two it asks the printer service's `/api/session/check` first, so a caller who is not let in gets 401, and it removes the session cookie from every request the filament service receives ([`docker/Caddyfile`](../../docker/Caddyfile)). The proxy waits only for the printer service, so the workshop opens while the filament service is still starting. `docker compose down -v` removes the containers and the database. Nothing is mocked. A printer is reached at the address you type. Use `host.docker.internal` when that printer is on this machine. Sign-in starts off, so the workshop and Settings open without a provider. Settings is where a provider is added and where Require sign-in is turned on. Turning it on is refused until a provider is saved. Exporting the provider variables before Compose starts still saves that first provider, including the authorize, token, and user URLs when it is OAuth. Those variables do not turn Require sign-in on. There is no environment file. This stack is not the Postgres behind `cargo test`, and it does not run Helm, object storage, or a collector.

`e2e/run.sh` starts the same Compose file with `e2e/compose.yaml` added, under the project name `prism3d-e2e`, so it does not reuse or delete a workshop you already started. That extra file is only for Playwright. It serves the Mock Service Worker handlers, and the scenarios sign in, add a printer, and reach the filament service through the proxy and the real services. Add the next scenario beside those as the product grows.

## Authority

Reading and editing this checkout is not permission to contact a live printer, Home Assistant, RustFS, CloudNativePG, or the Aurora cluster. Those actions need an explicit target and an explicit yes.

Do not commit credentials, access codes, tokens, or a dump of a private workshop. Do not copy PrintBuddy or Bambuddy source into this tree. Use those programs to learn behavior, then write Prism3D's own code. The license is the [GNU AGPL v3 or later](../../LICENSE), recorded in [ADR 0002](../adr/0002-agpl.md).

## Decisions

A decision that constrains later code becomes an [ADR](../adr/README.md). A rule about what a person sees or does in the workshop goes in [design mandates](../design/README.md). Neither file is a backlog. The backlog is the GitHub Project.

This repository does not use BMad.
