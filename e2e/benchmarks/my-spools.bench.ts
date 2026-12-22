import { expect, type Locator, type Page, test } from "@playwright/test";
import { required } from "../required";
import { signIn } from "../sign-in";
import { evidenceOf } from "./summary";

const INVENTORY = 400;
const GROUP_SIZE = 20;
const MATCHES = 80;
const QUERY = "bench-target";
const WARMUPS = 3;
const ROUNDS = 20;
const METRIC = "My Spools search (400 spools)";

/** Seed only an empty benchmark workshop, through the same spools API the app uses. */
async function seed(page: Page) {
  const shelf = await page.request.get("/api/filament/spools");
  expect(shelf.ok()).toBe(true);
  expect((await shelf.json()).counts.spools, "only seed a fresh benchmark database").toBe(0);
  for (let count = 0; count < INVENTORY; count += GROUP_SIZE) {
    const response = await page.request.post("/api/filament/spools", {
      data: {
        custom: {
          from: null,
          values: {
            brand: "Benchmark Plastics",
            "filament.name": `Fixture PLA ${count / GROUP_SIZE + 1}`,
            "filament.material": "PLA",
            "color.name": "Fixture blue",
            "color.hex": "#3456A8",
          },
        },
        count: GROUP_SIZE,
        starting_weight_grams: 1000,
        bought_as: "spool",
        seller: count < MATCHES ? QUERY : "bench-control",
        size: { weight: 1000, diameter: 1.75, refill: false },
      },
    });
    expect(response.status(), `seed group ${count / GROUP_SIZE + 1}: ${await response.text()}`).toBe(201);
  }
}

/** Measure in the browser, not on Playwright's clock or its assertion polling interval. */
async function measureSearch(page: Page, search: Locator, tally: Locator) {
  const count = await tally.elementHandle();
  await search.evaluate(
    (input, { count, expected }) => {
      performance.clearMeasures("spool-filter");
      // Allow a paint of the committed result before recording the end.
      const finishAfterPaint = (start: number) =>
        requestAnimationFrame(() => requestAnimationFrame(() => performance.measure("spool-filter", { start })));
      input.addEventListener(
        "input",
        () => {
          const start = performance.now();
          const observer = new MutationObserver(() => {
            if (count.textContent !== expected) return;
            observer.disconnect();
            finishAfterPaint(start);
          });
          observer.observe(count, { childList: true, subtree: true, characterData: true });
        },
        { capture: true, once: true },
      );
    },
    { count, expected: `${MATCHES} spools` },
  );
  await search.fill(QUERY);
  const measured = await page.waitForFunction(
    () => performance.getEntriesByName("spool-filter", "measure")[0]?.duration,
    undefined,
    { timeout: 5000 },
  );
  await count.dispose();
  return measured.jsonValue();
}

test(METRIC, async ({ page, baseURL, browser }, info) => {
  expect(baseURL, "benchmark must target its disposable workshop").toBe("http://127.0.0.1:18080");
  await signIn(page);
  await seed(page);
  await page.goto("/filament/spools");
  const search = page.getByRole("searchbox", { name: "Find a spool" });
  const tally = page.locator("[aria-live=polite]").filter({ hasText: /^\d+ spools$/ });
  const rows = page.getByRole("listitem");
  const samples: number[] = [];
  for (let round = 0; round < WARMUPS + ROUNDS; round++) {
    await search.clear();
    await expect(tally).toHaveText(`${INVENTORY} spools`);
    await expect(rows).toHaveCount(INVENTORY);
    const sample = await measureSearch(page, search, tally);
    await expect(rows).toHaveCount(MATCHES);
    await expect(rows.first()).toBeVisible();
    if (round >= WARMUPS) samples.push(required(sample, "a measured search"));
  }
  const evidence = evidenceOf(METRIC, samples);
  const contentType = "application/json";
  await info.attach("repowise-benchmark", { body: JSON.stringify(evidence), contentType });
  await info.attach("benchmark-samples", {
    body: JSON.stringify({
      browser: browser.version(),
      inventory: INVENTORY,
      matches: MATCHES,
      warmups: WARMUPS,
      samples_ms: samples,
    }),
    contentType,
  });
  console.log(
    `${METRIC}: ${required(evidence.benchmarks[0], "the benchmark summary").median.toFixed(1)} ms median over ${samples.length} rounds`,
  );
});
