import { arch, cpus, platform, release } from "node:os";
import { test } from "@playwright/test";
import { required } from "../required";
import { evidenceOf } from "./summary";
import { CPU_RATE, configurePhone, measureStartup, PHONE, STARTUP_NETWORK } from "./workshop-browser";
import { enrollWorkshop, FLEET_SIZE, printerList, seedWorkshop } from "./workshop-fixture";
import { measureTelemetry } from "./workshop-telemetry";

test("#552 built workshop: cold phone startup and one-second full-fleet telemetry", async ({
  browser,
  page,
  baseURL,
}, info) => {
  const origin = required(baseURL, "the disposable benchmark origin");
  const revision = process.env["WORKSHOP_BENCH_REVISION"];
  if (!revision || !/^[0-9a-f]{40}$/.test(revision)) throw new Error("Set WORKSHOP_BENCH_REVISION to the built SHA.");
  await test.step("enroll and seed the empty workshop through its APIs", async () => {
    await enrollWorkshop(page, origin);
    await seedWorkshop(page.request);
  });
  const cookies = await page.context().cookies();
  const printers = await printerList(page.request);
  await page.close();

  const startup = await test.step("measure cold signed-in navigation to /", () =>
    measureStartup(browser, origin, cookies));
  const telemetry = await test.step("replay one full-fleet telemetry burst per second", async () => {
    const context = await browser.newContext({ ...PHONE, baseURL: origin, serviceWorkers: "block" });
    try {
      await context.addCookies(cookies);
      const workshop = await context.newPage();
      const cdp = await configurePhone(context, workshop, false);
      return await measureTelemetry(workshop, cdp, origin, printers);
    } finally {
      await context.close();
    }
  });
  const benchmarks = [
    evidenceOf(
      "Workshop first usable fleet screen",
      startup.samples.map((sample) => sample.usableMs),
    ),
    evidenceOf(
      "Workshop telemetry renderer tasks per tick",
      telemetry.samples.map(({ durations }) => required(durations["TaskDuration"], "renderer tasks per tick")),
    ),
    evidenceOf(
      "Workshop telemetry script per tick",
      telemetry.samples.map(({ durations }) => required(durations["ScriptDuration"], "script time per tick")),
    ),
  ].flatMap(({ benchmarks }) => benchmarks);
  const results = {
    revision,
    browser: browser.version(),
    host: { arch: arch(), platform: platform(), release: release(), cpu: cpus()[0]?.model },
    profile: {
      phone: PHONE,
      cpuFactor: CPU_RATE,
      startupNetwork: STARTUP_NETWORK,
      telemetryNetwork: "unshaped loopback",
    },
    fleetSize: FLEET_SIZE,
    startup,
    telemetry,
    benchmarks,
  };
  await info.attach("workshop-benchmark", { body: JSON.stringify(results, null, 2), contentType: "application/json" });
  for (const metric of benchmarks) {
    console.log(`${metric.name}: ${metric.median.toFixed(1)} ms median (n=${metric.rounds})`);
  }
  console.log(
    "Startup bytes by run:",
    startup.samples.map(({ transferredBytes, encodedBytes, decodedBytes }) => ({
      transferredBytes,
      encodedBytes,
      decodedBytes,
    })),
  );
});
