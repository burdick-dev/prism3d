import { expect } from "@playwright/test";
import { test } from "./browser-stream";
import { card, listPath, printer, workshopApi } from "./workshop-fixture";

test("a live printer notice adds or removes a card without rereading the printer list", async ({ page, stream }) => {
  // The HTTP list never contains the new printer. Only the live notice can render it.
  await workshopApi(page, () => [printer("atlas", "Atlas")]);
  let reads = 0;
  await page.route(listPath, (route) => {
    if (route.request().method() === "GET") reads++;
    return route.fallback();
  });
  await page.route("**/api/printers/events", (route) =>
    route.fulfill({ status: 307, headers: { location: stream.url } }),
  );
  const connected = page.waitForResponse(stream.url);
  await page.goto("/");
  expect((await connected).headers()["content-type"]).toBe("text/event-stream");
  await expect(card(page, "Atlas")).toBeVisible();
  // Opening the stream reconciles the list once. Subsequent record notices carry their own data.
  await expect.poll(() => reads).toBeGreaterThanOrEqual(2);
  const initialReads = reads;
  stream.publish("printer", printer("streamed", "Streamed"));
  await expect(card(page, "Streamed")).toBeVisible();
  stream.publish("removed", { id: "streamed" });
  await expect(card(page, "Streamed")).toHaveCount(0);
  await expect(card(page, "Atlas")).toBeVisible();
  expect(reads).toBe(initialReads);
});
