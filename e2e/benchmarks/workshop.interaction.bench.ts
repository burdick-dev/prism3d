import { expect, test } from "@playwright/test";
import { composedState } from "../composed-setup.config";
import { required } from "../required";
import { remainingWeight } from "../spool-reading";
import { addSlotPrinter, addSlotSpool, openSlotDetails, slotWeight } from "../workshop-spool";
import { benchmark, liveUpdate } from "./interaction";

test.use({
  async storageState({ baseURL }, use) {
    expect(baseURL).toBe(`http://localhost:${process.env["PRISM3D_E2E_PORT"]}`);
    await use(JSON.parse(required(process.env[composedState], "the composed sandbox session")));
  },
});

test("Workshop: weigh in Filament to live Printers reading", async ({ page, context }, info) => {
  const { path } = await addSlotSpool(page, await addSlotPrinter(page));
  const stream = page.waitForResponse("**/api/filament/events");
  await page.goto("/");
  const slot = await openSlotDetails(page);
  await expect(slot.getByRole("link", { name: "Open spool →" })).toHaveAttribute("href", path);
  const reading = remainingWeight(slot);
  await expect(reading).toHaveAttribute("value", String(slotWeight));
  expect((await stream).headers()["content-type"]).toBe("text/event-stream");
  const writer = await context.newPage();
  await writer.goto(path);
  await page.bringToFront();
  await benchmark(info, info.title, async (round) => {
    const grams = slotWeight - round - 1;
    const sample = await liveUpdate(
      page,
      writer,
      { path: `/api${path}/weight`, data: { remaining_grams: grams }, status: 200 },
      { selector: `article filament-spool data[aria-label="Remaining weight"][value="${grams}"]` },
    );
    await expect(reading).toHaveAttribute("value", String(grams));
    return sample;
  });
});
