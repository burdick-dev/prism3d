import { expect, test } from "@playwright/test";
import { fixture, json } from "./api";
import { librarySpool } from "./stock";

const LONG = "ABCDEFGHIJKLMNOPQRSTUVWXYZ".repeat(4);
const spool = `/filament/spools/${librarySpool.code}`;
const today = "2026-05-08T12:00:00Z";

function print(name: string, state: string, grams: number) {
  return { job_id: name, name, printer: "H2D Workshop", at: today, state, progress: 0.4, grams };
}

test("on a phone, Recent prints lists the latest three without the printer, and a long name stays in its column", async ({
  context,
  page,
}) => {
  await page.clock.setFixedTime(new Date(today));
  await fixture(context, {
    [`GET /api${spool}`]: json({
      ...librarySpool,
      prints: [
        print(LONG, "printing", 42),
        print("Bracket", "finished", 118),
        print("Benchy", "failed", 6),
        print("Swatch", "stopped", 23),
      ],
    }),
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto(spool);

  const prints = page.getByRole("region", { name: "Recent prints" });
  const rows = prints.getByRole("listitem");
  await expect(rows).toHaveCount(3);
  // A phone's line under the name is the day and the state, with no printer.
  const line = async () => ((await rows.first().locator("small").textContent()) ?? "").split(" · ");
  await expect.poll(line).toEqual(["Today", "printing"]);
  await expect(rows.first().getByText("42 g", { exact: true })).toBeVisible();
  await expect(prints.getByText("H2D Workshop")).toHaveCount(0);

  // Where the name's text ends, not its box: a word too long for its column spills out of it.
  const textEnd = await rows
    .first()
    .getByText(LONG)
    .evaluate((name) => {
      const range = document.createRange();
      range.selectNodeContents(name);
      return Math.max(...Array.from(range.getClientRects(), (rect) => rect.right));
    });
  const grams = await rows.first().getByText("42 g", { exact: true }).boundingBox();
  if (!grams) throw new Error("the grams are not laid out");
  expect(textEnd).toBeLessThanOrEqual(grams.x);
});
