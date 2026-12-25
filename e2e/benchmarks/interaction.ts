import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, type Locator, type Page, type TestInfo } from "@playwright/test";
import { required } from "../required";
import { evidenceOf } from "./summary";

const WARMUPS = 3;
const ROUNDS = 20;
const RESULT_TIMEOUT_MS = 10_000;

type Target = { selector: string; text?: string };
type Sample = { renderedMs: number; afterPaintMs: number };

// Arm before the write: the live event can arrive before the writer receives its response.
// The two tabs have different time origins. Compare timestamps, never Playwright polling times.
async function observe(page: Page, target: Target) {
  await page.evaluate(({ selector, text }) => {
    const ready = () =>
      Array.from(document.querySelectorAll(selector)).some(
        (node) =>
          (text === undefined || node.textContent?.trim() === text) &&
          node.getClientRects().length > 0 &&
          getComputedStyle(node).visibility === "visible",
      );
    if (ready()) throw new Error("Interaction result already visible before the write");
    for (const name of ["click", "rendered", "after-paint"]) performance.clearMarks(name);
    const inspect = () => {
      if (!ready()) {
        requestAnimationFrame(inspect);
        return;
      }
      performance.mark("rendered");
      requestAnimationFrame(() => performance.mark("after-paint"));
    };
    requestAnimationFrame(inspect);
  }, target);
}

async function result(page: Page, start?: number): Promise<Sample> {
  await page.waitForFunction(() => performance.getEntriesByName("after-paint").length > 0, undefined, {
    timeout: RESULT_TIMEOUT_MS,
  });
  const timing = await page.evaluate(() => {
    const at = (name: string) => performance.getEntriesByName(name, "mark")[0]?.startTime;
    return { origin: performance.timeOrigin, click: at("click"), rendered: at("rendered"), end: at("after-paint") };
  });
  const begin = start === undefined ? required(timing.click, "click timestamp") : start - timing.origin;
  const renderedMs = required(timing.rendered, "render timestamp") - begin;
  const afterPaintMs = required(timing.end, "paint opportunity") - begin;
  expect(renderedMs).toBeGreaterThanOrEqual(0);
  expect(afterPaintMs).toBeGreaterThan(renderedMs);
  return { renderedMs, afterPaintMs };
}

export async function clickToRender(button: Locator, target: Target) {
  const page = button.page();
  await observe(page, target);
  await button.evaluate((element) => {
    element.addEventListener("click", () => performance.mark("click"), { capture: true, once: true });
  });
  await button.click();
  return result(page);
}

export async function liveUpdate(
  page: Page,
  writer: Page,
  request: { path: string; data: object; status: number },
  target: Target,
) {
  await observe(page, target);
  const write = await writer.evaluate(async ({ path, data }) => {
    const body = JSON.stringify(data);
    const start = performance.now();
    const response = await fetch(path, { method: "POST", headers: { "Content-Type": "application/json" }, body });
    return { start: performance.timeOrigin + start, status: response.status, responseMs: performance.now() - start };
  }, request);
  expect(write.status).toBe(request.status);
  return { ...(await result(page, write.start)), responseMs: write.responseMs };
}

export async function benchmark(info: TestInfo, name: string, measure: (round: number) => Promise<Sample>) {
  const samples: Sample[] = [];
  for (let round = 0; round < WARMUPS + ROUNDS; round++) {
    const sample = await measure(round);
    if (round >= WARMUPS) samples.push(sample);
  }
  const summary = evidenceOf(
    name,
    samples.map((sample) => sample.afterPaintMs),
  );
  const evidence = required(summary.benchmarks[0], "the benchmark summary");
  console.log(`${name}: ${evidence.median.toFixed(1)} ms median over ${evidence.rounds} rounds`);
  // One scenario per fresh sandbox. Never upload the browser session or a full network trace.
  const directory = info.project.outputDir;
  await writeFile(join(directory, "benchmark-samples.json"), JSON.stringify({ name, warmups: WARMUPS, samples }));
  await writeFile(join(directory, "repowise-benchmark.json"), JSON.stringify(summary));
}
