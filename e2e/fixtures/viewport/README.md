# Local worker viewport proof (#557)

Run from the repository root in a disposable checkout, with port 4176 free:

```sh
bun install --frozen-lockfile
bun run build:bare
cd e2e
bun install --frozen-lockfile
bunx tsc --noEmit
bunx playwright install chromium
bunx playwright test -c viewport-proof.config.ts --reporter=line
```

The fixture server binds only to loopback. It builds `plate-fixture`, `project-fixture` and the single `proof-viewport` publication with the shared app Vite configuration into a temporary directory. Each document installs just its own layout and the proof publisher, and resolves Lit and the runtime to the existing bare-host artifacts. The plate layout puts the tools above a build plate; the project layout has a file figure and an inspector. Neither layout imports the viewer or the other app. To see the same fixtures interactively, after the bare-host build run `bun e2e/fixtures/viewport/server.ts` from the repository root and open `http://127.0.0.1:4176/plate` or `/project`.

One session in each document lends the same command/snapshot port to the controls and the viewer. The stand-in worker is the only model writer. It projects a wireframe cube and paints to a transferred 240 × 160 OffscreenCanvas 2D surface, or emits eight projected points for a main-thread canvas fallback. The Playwright proof checks actual canvas pixel changes, latest state in both subscribers, fresh canvas ownership on remount, and recovery after a missing worker script. The fallback case masks `transferControlToOffscreen` in Chromium; it does not pretend to test another browser. Starting Chromium with a fresh profile is important: the proof uses no application sign-in, services or credentials.

## Reading the measurements

Each app records three idle and three busy rotations. A browser observer measures from the Chromium click event timestamp to the Lit viewport's next turn in the DOM. It records `requestAnimationFrame` callback intervals while the worker reports busy. The worker spins in 100 chunks of about 10 ms each and yields to its task queue between chunks. `workMs` is the sum of the measured wall time inside chunks, not CPU time from an OS profiler. The test asserts that each busy turn reached both subscribers and the canvas changed while the worker was still busy; it does not assert an FPS or latency budget. The summary prints as JSON; raw frame intervals are attached to the Playwright results. The PR records the candidate's browser/device profile and results.

The idle turns are a control for the instrumented interaction in the same document, not a benchmark against a main-thread engine. Click-to-DOM is not click-to-photon, and animation-frame callback gaps do not prove GPU presentation. The cube, one worker, small messages and cooperative spin leave out engine loading, non-yielding WASM, fan-out to large numbers of elements, large mesh transfers, device pixel ratio or resize changes, and graphics-context recovery. This does not establish WebGL/WebGPU availability, browser/driver parity, phone or tablet performance, Supervisor ingress behavior, or a fallback budget for real models.

## Removal

These fixtures and their URLs are local tests only, with no release, route, flag or package wiring. They remain after the Workshop cutover: Projects renders its mesh preview on the main thread, Printers renders camera and reference photos, and Production publishes a placeholder. None places a shared worker-backed viewer.

The [#558 viewport follow-up](https://github.com/prism3d-app/prism3d/issues/558#issuecomment-8003648152) is to prove the same publication in two shipped layouts. Their owner suites must demonstrate viewer and control updates during worker load, bounded fallback on transfer failure, detach/remount with the model unchanged, and a usable host and reload recovery after worker failure. Then remove this directory, `e2e/viewport-proof.*` and its TypeScript paths. Keep the ADR and migrate the checks, not the stand-in engine or layouts.
