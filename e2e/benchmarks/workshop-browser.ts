import { type Browser, type BrowserContext, expect, type Page, type Request } from "@playwright/test";
import { required } from "../required";
import { FIRST_PRINTER, FLEET_SIZE, SPOOL_COLOR } from "./workshop-fixture";

export const PHONE = {
  viewport: { width: 390, height: 844 },
  deviceScaleFactor: 2,
  isMobile: true,
  hasTouch: true,
};
export const CPU_RATE = 4;
export const STARTUP_NETWORK = {
  offline: false,
  latency: 150,
  downloadThroughput: 1_600_000 / 8,
  uploadThroughput: 750_000 / 8,
};
const QUIET_MS = 750;
const READY_MARK = "usable-fleet";
const STARTUP_WARMUPS = 1;
const STARTUP_ROUNDS = 7;

export function firstCard(page: Page) {
  return page.getByRole("article").filter({ has: page.getByRole("heading", { name: FIRST_PRINTER, exact: true }) });
}

export async function verifyFleet(page: Page) {
  await expect(page.getByRole("article")).toHaveCount(FLEET_SIZE);
  await expect(firstCard(page).getByRole("progressbar", { name: "Job progress" })).toHaveAttribute(
    "aria-valuenow",
    "40",
  );
}

export async function showSpool(page: Page) {
  const card = firstCard(page);
  await card.getByRole("button", { name: "Ext 1 PLA", exact: true }).tap();
  const slot = card.getByRole("region", { name: "Filament in External 1", exact: true });
  await expect(slot.getByText(SPOOL_COLOR, { exact: true })).toBeVisible();
  await expect(slot.getByRole("link", { name: "Open spool →", exact: true })).toBeVisible();
}

export async function configurePhone(context: BrowserContext, page: Page, throttleNetwork: boolean) {
  const cdp = await context.newCDPSession(page);
  await cdp.send("Network.enable");
  await cdp.send("Network.setCacheDisabled", { cacheDisabled: true });
  await cdp.send("Emulation.setCPUThrottlingRate", { rate: CPU_RATE });
  if (throttleNetwork) await cdp.send("Network.emulateNetworkConditions", STARTUP_NETWORK);
  return cdp;
}

/** Observe readiness in the document, not at the next Playwright assertion retry. */
async function markReadiness(page: Page) {
  await page.addInitScript(
    ({ first, size, mark }) => {
      performance.setResourceTimingBufferSize(2048);
      const inView = (element: Element | undefined | null) => {
        if (!element || getComputedStyle(element).visibility !== "visible") return false;
        const { x, y, width, height } = element.getBoundingClientRect();
        const hit = document.elementFromPoint(x + width / 2, y + height / 2);
        return width > 0 && height > 0 && element.contains(hit);
      };
      const ready = () => {
        const cards = document.querySelectorAll("main article");
        const card = cards[0];
        if (cards.length !== size || !card?.querySelector('[role="progressbar"][aria-valuenow="40"]')) return false;
        const heading = Array.from(card.querySelectorAll("h2,h3")).find((node) => node.textContent === first);
        return inView(heading) && inView(card.querySelector(`button[aria-label="Actions for ${first}"]:enabled`));
      };
      let scheduled = false;
      const observer = new MutationObserver(() => {
        if (scheduled) return;
        scheduled = true;
        requestAnimationFrame(() => {
          scheduled = false;
          if (!ready()) return;
          observer.disconnect();
          // A ready layout had a paint opportunity before this frame callback.
          requestAnimationFrame(() => performance.mark(mark));
        });
      });
      observer.observe(document, { subtree: true, childList: true, attributes: true, characterData: true });
    },
    { first: FIRST_PRINTER, size: FLEET_SIZE, mark: READY_MARK },
  );
}

function finiteRequests(page: Page) {
  const pending = new Set<Request>();
  let lastChange = performance.now();
  page.on("request", (request) => {
    if (request.resourceType() === "eventsource") return;
    pending.add(request);
    lastChange = performance.now();
  });
  const finished = (request: Request) => {
    if (pending.delete(request)) lastChange = performance.now();
  };
  page.on("requestfinished", finished);
  page.on("requestfailed", finished);
  return () => pending.size === 0 && performance.now() - lastChange >= QUIET_MS;
}

function completedResources(page: Page) {
  return page.evaluate(() =>
    [...performance.getEntriesByType("navigation"), ...performance.getEntriesByType("resource")].flatMap((entry) => {
      if (!(entry instanceof PerformanceResourceTiming) || new URL(entry.name).origin !== location.origin) return [];
      return [
        {
          path: new URL(entry.name).pathname,
          type: entry.initiatorType,
          transferredBytes: entry.transferSize,
          encodedBytes: entry.encodedBodySize,
          decodedBytes: entry.decodedBodySize,
        },
      ];
    }),
  );
}

function bytes(resources: Awaited<ReturnType<typeof completedResources>>) {
  return resources.reduce(
    (sum, resource) => ({
      transferredBytes: sum.transferredBytes + resource.transferredBytes,
      encodedBytes: sum.encodedBytes + resource.encodedBytes,
      decodedBytes: sum.decodedBytes + resource.decodedBytes,
    }),
    { transferredBytes: 0, encodedBytes: 0, decodedBytes: 0 },
  );
}

async function coldSample(page: Page) {
  await markReadiness(page);
  const quiet = finiteRequests(page);
  const response = await page.goto("/", { waitUntil: "commit" });
  expect(response?.status()).toBe(200);
  expect(response?.request().redirectedFrom()).toBeNull();
  const mark = await page.waitForFunction(
    (name) => performance.getEntriesByName(name, "mark")[0]?.startTime,
    READY_MARK,
    { polling: 100, timeout: 20_000 },
  );
  const usableMs = required(await mark.jsonValue(), "the first usable fleet mark");
  await verifyFleet(page);
  await page.waitForLoadState("load");
  await expect.poll(quiet, { timeout: 20_000 }).toBe(true);
  const resources = await completedResources(page);
  expect(resources.some((resource) => resource.type === "script" && resource.transferredBytes > 0)).toBe(true);
  await showSpool(page);
  await expect.poll(quiet, { timeout: 20_000 }).toBe(true);
  const firstSpoolResources = (await completedResources(page)).slice(resources.length);
  return {
    usableMs,
    ...bytes(resources),
    resources,
    firstSpool: { ...bytes(firstSpoolResources), resources: firstSpoolResources },
  };
}

export async function measureStartup(
  browser: Browser,
  baseURL: string,
  cookies: Awaited<ReturnType<BrowserContext["cookies"]>>,
) {
  const samples = [];
  for (let round = 0; round < STARTUP_WARMUPS + STARTUP_ROUNDS; round++) {
    const context = await browser.newContext({ ...PHONE, baseURL, serviceWorkers: "block" });
    try {
      await context.addCookies(cookies);
      const page = await context.newPage();
      await configurePhone(context, page, true);
      const sample = await coldSample(page);
      if (round >= STARTUP_WARMUPS) samples.push(sample);
    } finally {
      await context.close();
    }
  }
  return { warmups: STARTUP_WARMUPS, samples };
}
