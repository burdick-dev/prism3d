import { createServer, type ServerResponse } from "node:http";
import { setTimeout } from "node:timers/promises";
import { type CDPSession, expect, type Page } from "@playwright/test";
import { required } from "../required";
import { firstCard, showSpool, verifyFleet } from "./workshop-browser";
import { FLEET_SIZE } from "./workshop-fixture";
import { observeUpdates, verifyTick } from "./workshop-update-scope";

const PERIOD_MS = 1000;
const WARMUPS = 3;
const ROUNDS = 15;
const COUNTERS = ["TaskDuration", "ScriptDuration", "LayoutDuration", "RecalcStyleDuration"] as const;
const START_PROGRESS = 41;

/** Put recorded-shape printer snapshots on the actual EventSource transport, one per card. */
async function streamFixture(page: Page, baseURL: string) {
  let stream: ServerResponse | undefined;
  const server = createServer((request, response) => {
    if (request.url !== "/events" || request.headers.origin !== baseURL || stream) {
      response.writeHead(404).end();
      return;
    }
    stream = response;
    response.writeHead(200, {
      "Content-Type": "text/event-stream",
      "Cache-Control": "no-store",
      "Access-Control-Allow-Origin": baseURL,
    });
    response.write(": open\n\n");
  });
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Expected the loopback replay fixture address");
    await page.route("**/api/printers/events", (route) =>
      route.fulfill({ status: 307, headers: { location: `http://127.0.0.1:${address.port}/events` } }),
    );
  } catch (error) {
    server.close();
    throw error;
  }
  return {
    send: (frames: string) => required(stream, "the workshop's connected EventSource").write(frames),
    opened: () => stream !== undefined,
    close: () => {
      stream?.destroy();
      server.close();
    },
  };
}

async function readCounters(cdp: CDPSession) {
  const { metrics } = await cdp.send("Performance.getMetrics");
  const totals = new Map(metrics.map(({ name, value }) => [name, value]));
  return COUNTERS.map((name) => required(totals.get(name), `the Chrome ${name} metric`) * 1000);
}

function telemetryFrame(printers: readonly Record<string, unknown>[], progress: number) {
  return printers
    .map(
      (printer) =>
        `event: printer\ndata: ${JSON.stringify({
          ...printer,
          job_progress: progress / 100,
          bed_temp: 51 + (progress % 2),
        })}\n\n`,
    )
    .join("");
}

async function measureTicks(
  cdp: CDPSession,
  printers: readonly Record<string, unknown>[],
  send: (frames: string) => void,
  scope: Awaited<ReturnType<typeof observeUpdates>>,
) {
  const samples = [];
  for (let round = 0; round < WARMUPS + ROUNDS; round++) {
    const progress = START_PROGRESS + round;
    const frames = telemetryFrame(printers, progress);
    const before = await readCounters(cdp);
    const started = performance.now();
    send(frames);
    // This timer sets the workload cadence; it is not used to decide if the UI updated.
    await setTimeout(PERIOD_MS);
    const after = await readCounters(cdp);
    const windowMs = performance.now() - started;
    const outcome = await scope.evaluate((audit, reading) => audit.read(reading, 51 + (reading % 2)), progress);
    verifyTick(outcome, progress);
    if (round >= WARMUPS) {
      const durations = Object.fromEntries(
        COUNTERS.map((name, index) => [name, required(after[index], name) - required(before[index], name)]),
      );
      samples.push({ progress, windowMs, bytes: Buffer.byteLength(frames), durations, outcome });
    }
  }
  return samples;
}

export async function measureTelemetry(
  page: Page,
  cdp: CDPSession,
  baseURL: string,
  printers: readonly Record<string, unknown>[],
) {
  expect(printers).toHaveLength(FLEET_SIZE);
  const fixture = await streamFixture(page, baseURL);
  try {
    await page.goto("/");
    await verifyFleet(page);
    await showSpool(page);
    const slot = firstCard(page).getByRole("button", { name: "Ext 1 PLA", exact: true });
    await slot.focus();
    await expect(slot).toBeFocused();
    await expect.poll(fixture.opened).toBe(true);
    const scope = await observeUpdates(page);
    await cdp.send("Performance.enable");
    let deliveries = 0;
    cdp.on("Network.eventSourceMessageReceived", (event) => {
      if (event.eventName === "printer") deliveries++;
    });
    const samples = await measureTicks(cdp, printers, fixture.send, scope);
    await scope.evaluate((audit) => audit.close());
    expect(deliveries).toBe((WARMUPS + ROUNDS) * FLEET_SIZE);
    await expect(page.getByRole("region", { name: "Filament in External 1", exact: true })).toBeVisible();
    return { periodMs: PERIOD_MS, warmups: WARMUPS, samples };
  } finally {
    fixture.close();
  }
}
