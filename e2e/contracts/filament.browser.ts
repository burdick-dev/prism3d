import { expect, type Page } from "@playwright/test";
import { remainingWeight } from "../spool-reading";
import { createSpool, spoolPath, test } from "./fixture";

const exact = { exact: true };
const unknownCode = "ZZZZZZZZZZZZ";

function mount(page: Page, code: string, view?: "weight") {
  return page.evaluate(({ code, view }) => window.contractHost.mountSpool(code, view), { code, view });
}

test("renders a saved spool's exact stock and canonical link for a lowercase code", async ({ host }) => {
  const { page, prefix } = host;
  const code = await createSpool(host);
  await host.open();
  await mount(page, code.toLowerCase());
  const link = page.getByRole("link", { name: "Open spool →", ...exact });
  await expect(link).toHaveAttribute("href", `/filament/spools/${code}`);
  await expect(remainingWeight(page.getByRole("main"))).toHaveAttribute("value", "799.6");
  // The first browser read can be superseded when EventSource opens. Verify the HTTP shape with its own read.
  const answer = await page.request.get(`${prefix}${spoolPath(code)}`);
  expect(answer.status()).toBe(200);
  expect(await answer.json()).toMatchObject({
    code,
    remaining_grams: 799.6,
    starting_grams: 1000,
    archived_at: null,
    color: { name: "Moss sample" },
  });
});

test("refreshes the mounted Weight view from the spool notice after a write", async ({ host }) => {
  const { page, prefix } = host;
  const code = await createSpool(host);
  await host.open();
  const stream = page.waitForResponse(
    (response) => new URL(response.url()).pathname === `${prefix}/api/filament/events`,
  );
  const network = await page.context().newCDPSession(page);
  await network.send("Network.enable");
  const notices: unknown[] = [];
  network.on("Network.eventSourceMessageReceived", ({ eventName, data }) => {
    if (eventName === "spools") {
      const notice: unknown = JSON.parse(data);
      notices.push(notice);
    }
  });
  try {
    await mount(page, code, "weight");
    const weight = remainingWeight(page.getByRole("main"));
    await expect(weight).toHaveAttribute("value", "799.6");
    const events = await stream;
    expect(events.status()).toBe(200);
    expect(events.headers()["content-type"]).toBe("text/event-stream");
    const navigations: string[] = [];
    page.on("framenavigated", (frame) => {
      if (frame === page.mainFrame()) navigations.push(frame.url());
    });
    const saved = await host.write(`${spoolPath(code)}/weight`, { remaining_grams: 642.5 });
    expect(saved.status()).toBe(200);
    await expect.poll(() => notices).toContainEqual({ ids: [code] });
    await expect(weight).toHaveAttribute("value", "642.5");
    await expect(page.getByRole("link", { name: "Open spool →", ...exact })).toHaveCount(0);
    expect(navigations).toEqual([]);
  } finally {
    await network.detach();
  }
});

test("reports a missing spool instead of offering a link or zero stock", async ({ host }) => {
  const { page, prefix } = host;
  await host.open();
  const answer = page.waitForResponse(
    (response) => new URL(response.url()).pathname === `${prefix}${spoolPath(unknownCode)}`,
  );
  await mount(page, unknownCode);
  await expect(page.getByRole("status", { name: "Spool not found", ...exact })).toBeVisible();
  expect((await answer).status()).toBe(404);
  await expect(remainingWeight(page.getByRole("main"))).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Open spool →", ...exact })).toHaveCount(0);
});

test("opening the native stream refreshes stock through the ingress prefix without a notice", async ({ host }) => {
  const { page, prefix } = host;
  const code = await createSpool(host);
  const opening = Promise.withResolvers<void>();
  let grams = 799.6;
  await page.route(
    (url) => url.pathname === `${prefix}${spoolPath(code)}`,
    (route) =>
      route.fulfill({
        json: { code, remaining_grams: grams, starting_grams: 1000, archived_at: null, color: null },
      }),
  );
  await page.route(
    (url) => url.pathname === `${prefix}/api/filament/events`,
    async (route) => {
      await opening.promise;
      // Keep the fixture's live stream open; a finite reply would also trigger the runtime's drop recovery.
      await route.continue();
    },
  );
  await host.open();
  const weight = remainingWeight(page.getByRole("main"));
  try {
    await mount(page, code, "weight");
    await expect(weight).toHaveAttribute("value", "799.6");
    grams = 642.5;
  } finally {
    opening.resolve();
  }
  await expect(weight).toHaveAttribute("value", "642.5");
});

test("keeps a failed stock read distinct from missing and recovers when retried", async ({ host }) => {
  const { page, prefix } = host;
  const code = await createSpool(host);
  const path = `${prefix}${spoolPath(code)}`;
  // This case requires the user's retry. A stream opening could independently
  // refresh the read and remove the button before the click. The live-event
  // case above exercises that separate transport without intercepting it.
  await page.route(
    (url) => url.pathname === `${prefix}/api/filament/events`,
    (route) => route.fulfill({ status: 204 }),
  );
  let failed = true;
  await page.route(
    (url) => url.pathname === path,
    (route) => (failed ? route.fulfill({ status: 503 }) : route.continue()),
  );
  await host.open();
  await mount(page, code);
  const alert = page.getByRole("alert", { name: "Spool unavailable", ...exact });
  await expect(alert).toBeVisible();
  await expect(page.getByRole("link", { name: "Open spool →", ...exact })).toHaveCount(0);
  failed = false;
  await page.getByRole("button", { name: "Try again", ...exact }).click();
  await expect(remainingWeight(page.getByRole("main"))).toHaveAttribute("value", "799.6");
  await expect(alert).toHaveCount(0);
});
