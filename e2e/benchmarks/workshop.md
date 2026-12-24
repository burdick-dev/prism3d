# #552: built workshop benchmark

Use the **same harness and machine** for the React baseline (`76c23fdfc32e3dd9f6c66d935945d1f5eb6c9a00`) and the candidate. Run against the production images of each revision, not Vite or the bare host. Use different disposable Compose projects; run the measurements serially and avoid builds or other browser tests while sampling. Keep both runs on the same browser version.

## Workload and metrics

- **Workshop `/`:** a signed-in Admin, default Cards view, 24 printing Snapmaker U1s with four toolheads and one assigned 1 kg spool per printer. The app, proxy, storage, Filament and its APIs are real. Seeding uses the existing printer and Filament APIs. All Moonraker traffic stays in the printer service's Compose network namespace at the repository’s MSW fixture; no cameras or live integrations.
- **Cold startup:** 390 × 844 CSS pixels, DPR 2, mobile layout and touch, 4× Chrome renderer CPU slowdown, 150 ms added request latency, 1.6 Mbit/s down and 0.75 Mbit/s up. Use a new context per navigation, with only the session cookies copied. No browser cache or service workers. The server and browser executable are warm; discard one navigation and record seven.
- **First usable fleet screen:** milliseconds from navigation start to the frame after the first card’s heading and enabled Actions control are on screen and hit-testable, with its job progress and all 24 cards rendered. Browser frames mark the result; Playwright’s polling interval is not the stopwatch.
- **Startup bytes:** sum same-origin navigation and completed resource timings through 750 ms with no outstanding or new finite requests after readiness and the document `load` event. Record `transferSize` (Chrome’s reported transfer, including its header estimate), encoded response bodies, and decoded (raw) response bodies. This includes initial API reads, excludes the open event stream, and is not a packet capture or a total of all emitted build files. Also record the **additional** bytes after opening the first card’s loaded slot until the assigned spool is shown and requests settle. This separates first-screen bytes from lazily loaded spool assets.
- **One-second updates:** same phone viewport and CPU profile, unshaped loopback, first card’s real spool detail open. Replay the actual `/api/printers` snapshots at the `/api/printers/events` boundary of the browser, via a private native SSE connection. Each tick sends 24 `printer` events with changed progress and bed temperature; the stock entries do not change. The real server’s Moonraker polling interval is two seconds, so controlled replay is used only for this measurement. The harness checks that all 24 progress readings update on **every** tick and that Chrome received all the events. Discard three ticks, then record 15 windows. Chrome’s `TaskDuration`, `ScriptDuration`, `LayoutDuration` and `RecalcStyleDuration` deltas are renderer milliseconds per tick window; task time includes background work on the page and is not summed with its components. This is browser cost, not end-to-end delivery latency, backend polling cost, or hardware-phone performance.

## Run

Apply the harness files to the isolated baseline and candidate checkouts, leaving product files at the intended SHAs. Build the services from each revision’s Compose model: the React baseline has a separate `filament` container; from #537, the `prism3d` image serves Filament with its own `filament-postgres` database. If the candidate images are already built for the named project, skip the build and start them with this overlay and fresh databases. Use `WORKSHOP_BENCH_REVISION` to label the **built** revision, not the harness commit.

The current Docker build assembles the Workshop in `host/web/dist-release/workshop` and still installs it at `/app/web/dist`. Let each revision’s Dockerfile supply its own artifacts; do not substitute a local web build or mount bare-host output.

From the repository root, for the baseline:

```sh
export COMPOSE_PROJECT_NAME=prism3d-552-baseline-76c23fd
export WORKSHOP_BENCH_PORT=18652
export WORKSHOP_BENCH_REVISION=76c23fdfc32e3dd9f6c66d935945d1f5eb6c9a00
compose() {
  # Set the origin for the legacy Filament container as well as the Host.
  PRISM3D_PUBLIC_URL="http://localhost:$WORKSHOP_BENCH_PORT" \
    docker compose --env-file /dev/null -f compose.yaml -f e2e/compose.yaml \
      -f e2e/benchmarks/workshop.compose.yaml "$@"
}
compose config --quiet
compose build
compose up --no-build -d --wait
(cd e2e && bun install --frozen-lockfile)
```

On a host where Playwright can launch its pinned Chromium:

```sh
(
  cd e2e
  bunx playwright install chromium
  PLAYWRIGHT_JSON_OUTPUT_NAME=test-results/workshop-baseline.json \
    bunx playwright test -c playwright.workshop-benchmark.config.ts --reporter=line,json \
    --output=test-results/workshop-baseline-run
)
```

If Chrome cannot launch in the host sandbox, use the pinned Playwright image on a Docker host where `--network host` can reach the workshop’s published loopback port (the baseline used OrbStack). From the repository root:

```sh
(
  set -eu
  export PLAYWRIGHT_JSON_OUTPUT_NAME=test-results/workshop-baseline.json
  test "$(docker port "$COMPOSE_PROJECT_NAME-proxy-1" 8080/tcp)" = "127.0.0.1:$WORKSHOP_BENCH_PORT"
  WORKSHOP_BENCH_SETUP_CODE=$(docker logs "$COMPOSE_PROJECT_NAME-prism3d-1" 2>&1 |
    sed -nE 's/.*Setup code: ([A-Z0-9-]+).*/\1/p')
  test -n "$WORKSHOP_BENCH_SETUP_CODE"
  export WORKSHOP_BENCH_SETUP_CODE
  docker run --rm --init --network host --shm-size 512m \
    -e COMPOSE_PROJECT_NAME -e WORKSHOP_BENCH_PORT -e WORKSHOP_BENCH_REVISION \
    -e WORKSHOP_BENCH_SETUP_CODE -e PLAYWRIGHT_JSON_OUTPUT_NAME \
    -v "$PWD/e2e:/suite" -w /suite mcr.microsoft.com/playwright:v1.65.2-noble \
    node node_modules/@playwright/test/cli.js test -c playwright.workshop-benchmark.config.ts \
      --reporter=line,json --output=test-results/workshop-baseline-run
)
```

For the candidate, repeat with a new project such as `prism3d-552-candidate`, an unused loopback port such as `18653`, the actual built SHA and `workshop-candidate` instead of `workshop-baseline` in the result paths. The benchmark requires a new workshop each time because enrollment consumes the setup code. After a run, remove **only** its disposable project with `compose down -v`.

## Compare

The JSON report contains a `workshop-benchmark` attachment with each round, per-resource sizes, all tick windows, timing distributions, revision and browser/profile metadata. To extract it:

```sh
jq -r '.. | objects | select(.name? == "workshop-benchmark") | .body | @base64d' \
  e2e/test-results/workshop-baseline.json
```

Compare startup transferred and decoded bytes, first-spool incremental bytes, and median (plus range) for first usable screen and the renderer task and script time per tick. Report absolute values for both builds and `(candidate - baseline) / baseline` for relative changes; if baseline is zero report only the absolute change. Compare startup resource paths separately if a small total-byte change could be caused by API response variation rather than bundle changes.

### React baseline

Built from the exact baseline tree above and measured with Playwright 1.65.2, Chromium 159.0.8154.6 (full headless), and ARM64 OrbStack on an Apple M5 Pro. No candidate was included in this run.

| Metric | Baseline | Range | Samples |
| --- | ---: | ---: | ---: |
| Startup transferred bytes | 922,699 | same in every run | 7 |
| Startup encoded / decoded body bytes | 918,799 / 918,799 | same in every run | 7 |
| First-spool additional transferred / decoded bytes | 526 / 226 | same in every run | 7 |
| First usable fleet screen | 5,789.8 ms | 5,575.3–6,887.7 ms | 7 |
| Renderer tasks per full-fleet tick | 45.19 ms | 31.58–78.94 ms | 15 |
| Script per full-fleet tick | 22.99 ms | 12.20–49.63 ms | 15 |
| Layout per full-fleet tick | 6.71 ms | 1.95–12.35 ms | 15 |
| Style recalculation per full-fleet tick | 0.41 ms | 0.20–5.41 ms | 15 |

All 432 events (three warmups and 15 measured ticks × 24 printers) were received, and each tick changed all 24 progress readings. The measured windows were 1,003–1,013 ms and carried 53,612–53,636 bytes of SSE payload each.

## #556: full Lit Workshop checkpoint

This run compared the landed release-frame baseline `fe994f5005798f76d98bafb6f8bb5319dfa62ad9`
with the full Lit Workshop checkpoint `c0f0890c644a4f402ab257e120339927ead1971a`.
Both were production images built from `git archive`, on the same Apple ARM64
OrbStack host using Playwright 1.65.2 Chromium 159.0.8154.6. The two fresh
disposable projects used loopback ports 18656 and 18657 and were removed after
testing. The workload was the same as above: 24 printing U1s with 24 assigned
spools, with the first spool panel open for telemetry.

Each cell shows the median and observed min–max, not a single timing run.

| Metric | Baseline | Lit checkpoint | Samples each |
| --- | ---: | ---: | ---: |
| First usable fleet, ms | 5,446.2 (5,360.4–5,578.3) | 6,477.7 (6,272.6–6,582.8) | 7 |
| Startup transferred bytes | 778,541 (778,241–778,920) | 704,836 (constant) | 7 |
| First-spool additional transferred bytes | 9,242 (7,778–9,242) | 8,304 (7,778–8,304) | 7 |
| Renderer task time per tick, ms | 25.86 (14.40–44.86) | 38.10 (22.22–77.68) | 15 |
| Script time per tick, ms | 12.74 (7.04–29.44) | 3.41 (0.90–12.81) | 15 |
| Layout time per tick, ms | 4.37 (1.23–6.75) | 4.94 (1.18–10.15) | 15 |

Each run received all 432 events. Every tick changed the progress and Bed
reading on every card, and kept the same 24 article nodes in the same order.
In every measured window, both builds changed 72 progress parts and 24 Bed
parts. The baseline also wrote 107 attributes across unchanged spool or filter
controls. The Lit checkpoint wrote none of those attributes. Both runs changed
288 text parts for time left or finish time, values computed from progress for
this fixture. The baseline and checkpoint carried 53,613–53,637 bytes per tick.

This checkpoint transferred fewer bytes and ran less script per tick, but had
slower startup and higher total renderer task time. It is not evidence of an
overall speedup, or evidence for a later head. Reuse the same harness, with the
dedicated estimate-mutation bucket, and record fresh exact-head runs before
acceptance.

### #556 repeated comparison

The corrected update-scope audit was run serially on the same machine and pinned
Chromium: baseline A, candidate A, candidate B, baseline B. Each trial used a
fresh database, unique Compose project and OS-selected loopback port. The
baseline remained `fe994f5005798f76d98bafb6f8bb5319dfa62ad9`; the candidate
images were built from `6e80ef6699f2d2d319b032415baaaee535e7acce`.

| Median (minimum–maximum) | Baseline A | Candidate A | Baseline B | Candidate B |
| --- | ---: | ---: | ---: | ---: |
| Usable fleet, ms (7 each) | 5,487.5 (5,363.4–5,654.5) | 6,432.2 (6,310.5–6,471.0) | 5,388.2 (5,369.5–5,753.6) | 6,465.9 (6,253.3–6,585.1) |
| Transferred startup bytes (7 each) | 778,920 | 715,448 | 778,917 | 715,450 |
| Additional first-spool bytes (7 each) | 9,242 | 8,304 | 9,242 | 8,304 |
| Renderer task ms/tick (15 each) | 21.38 (8.91–52.22) | 50.17 (18.21–100.04) | 23.33 (13.15–62.10) | 33.99 (14.37–56.17) |
| Script ms/tick (15 each) | 11.40 (3.01–24.20) | 4.57 (1.01–21.36) | 11.54 (6.81–20.61) | 1.62 (0.77–8.88) |
| Layout ms/tick (15 each) | 4.31 | 5.73 | 4.27 | 5.23 |

All four trials received 432 events each. Every tick showed the expected
progress and Bed values on all 24 cards, with the original card nodes and the
focused slot button retained. Both candidate trials recorded 72 progress and
24 Bed mutations on each measured tick. Each also recorded 24 estimate mutations
on the 12 ticks when all 24 displayed estimates changed, and none on the
other three ticks. The candidate recorded no unrelated DOM mutations or
same-value writes. Each baseline trial recorded 107 mutations to unrelated
attributes on spool publications and filter inputs.

The candidate used fewer transferred bytes but took about one second longer to
become usable; both candidate trials completed requests for more separate
scripts and stylesheets. `TaskDuration` rose while `ScriptDuration` fell.
The counters and resource inventory do not identify the startup critical path
or break down the remaining renderer task time. This proves narrower DOM
updates, not a speedup.
