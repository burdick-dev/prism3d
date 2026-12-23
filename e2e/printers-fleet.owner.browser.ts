import { expect } from "@playwright/test";
import { test } from "./owner-session";

test("cards pack into the columns the window allows, and follow it when it narrows", async ({ page }) => {
  await page.goto("/");
  const printers: [string, string][] = [
    ["Pack A", "sandbox-token"],
    ["Pack B", "idle-token"],
    ["Pack C", "idle-token"],
    ["Pack D", "long-job-token"],
  ];
  for (const [name, token] of printers) {
    await page.getByRole("button", { name: "Add printer" }).first().click();
    await page.getByLabel("Printer name").fill(name);
    await page.getByLabel("Address").fill("127.0.0.1:9090");
    await page.getByLabel("API key").fill(token);
    await page.getByRole("button", { name: "Connect" }).click();
    await expect(page.getByRole("heading", { name, exact: true })).toBeVisible();
  }
  // Pack D's fans have names wider than a card: one fan can be set, and the firmware runs the
  // other, which says auto. Both open their graph.
  const fans = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Pack D", exact: true }) });
  await expect(fans.getByRole("button", { name: /^Rear electronics enclosure/ })).toBeVisible();
  await expect(fans.getByRole("button", { name: /^Mainboard\+power supply enclosure.*auto$/ })).toBeVisible();
  const list = page.locator(".cards");
  const layout = () =>
    list.evaluate((grid) => {
      const outer = grid.getBoundingClientRect();
      const cards = Array.from(grid.children).map((card) => card.getBoundingClientRect());
      const overlap = cards.some((a, i) =>
        cards.some(
          (b, j) =>
            i < j && a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1,
        ),
      );
      return {
        sized: cards.every((card) => card.width > 0 && card.height > 0),
        columns: new Set(cards.map((card) => Math.round(card.left))).size,
        overlap,
        inside: cards.every((card) => card.left >= outer.left - 1 && card.right <= outer.right + 1),
        // Nothing in a card, such as a tile with a long name, reaches past the card's edges.
        contained: Array.from(grid.children).every((card) => {
          const edge = card.getBoundingClientRect();
          return Array.from(card.querySelectorAll("*")).every((part) => {
            const box = part.getBoundingClientRect();
            return box.width === 0 || (box.left >= edge.left - 1 && box.right <= edge.right + 1);
          });
        }),
        count: cards.length,
      };
    });

  // The Connect button's last click can land over a filament slot after
  // resizing. Measure the cards, not a hover panel positioned over them.
  await page.mouse.move(0, 0);
  // Standard cards at 1900, 1280 and 600; compact ones at 720 and 390.
  for (const [width, columns] of [
    [1900, 3],
    [1280, 2],
    [720, 2],
    [600, 1],
    [390, 1],
    [1280, 2],
  ] as const) {
    await page.setViewportSize({ width, height: 1000 });
    await expect(async () => {
      const now = await layout();
      expect(now.sized).toBe(true);
      expect(now.columns).toBe(Math.min(columns, now.count));
      expect(now.overlap).toBe(false);
      expect(now.inside).toBe(true);
      expect(now.contained).toBe(true);
    }).toPass();
  }
});

// The change stream (ADR 0020): a printer added in another tab shows in the workshop without a
// reload, and without the list being read again: the stream carries the printer itself.
test("a printer added in another tab shows in the workshop without reading the list again", async ({
  page,
  context,
}) => {
  let reads = 0;
  page.on("request", (request) => {
    if (request.method() === "GET" && new URL(request.url()).pathname === "/api/printers") reads += 1;
  });
  const stream = page.waitForResponse("**/api/printers/events");
  await page.goto("/");
  expect((await stream).headers()["content-type"]).toBe("text/event-stream");
  // The list is read as the page opens and again as the stream opens.
  await expect.poll(() => reads).toBeGreaterThanOrEqual(2);
  const settled = reads;

  const other = await context.newPage();
  await other.goto("/");
  const status = await other.evaluate(async () => {
    const answer = await fetch("/api/printers", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ name: "Streamed", address: "127.0.0.1:9090", token: "sandbox-token" }),
    });
    return answer.status;
  });
  expect(status).toBeLessThan(300);

  await expect(page.getByRole("heading", { name: "Streamed" })).toBeVisible();
  expect(reads).toBe(settled);
});
