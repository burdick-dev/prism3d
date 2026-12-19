import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

async function simulatedFleet(page: Page) {
  const model = { id: "snapmaker-u1", name: "Snapmaker U1", protocol: "moonraker", drawing: "toolchanger" };
  const printer = { model, toolheads: [], bed_temp: 60, light_on: null };
  await page.route("**/api/printers", (route) =>
    route.fulfill({
      json: [
        {
          ...printer,
          id: "atlas",
          name: "Atlas",
          status: "connected",
          job_state: "paused",
          job_name: "bracket.3mf",
          job_progress: 0.62,
        },
        { ...printer, id: "core", name: "Core One", status: "unavailable", job_state: "standby" },
      ],
    }),
  );
  await page.route("**/api/printers/events", (route) => route.abort());
  await signIn(page);
}

for (const width of [1280, 390]) {
  test(`Compact keeps each printer's disclosure independent at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await simulatedFleet(page);
    const controls: string[] = [];
    page.on("request", (request) => {
      if (request.method() === "POST" && request.url().endsWith("/controls")) controls.push(request.url());
    });
    const mode = page.getByRole("group", { name: "Fleet view" });
    const atlas = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Atlas", exact: true }) });
    const core = page
      .getByRole("article")
      .filter({ has: page.getByRole("heading", { name: "Core One", exact: true }) });
    await expect(atlas.getByRole("heading", { name: "Temperatures" })).toBeVisible();
    await mode.getByRole("button", { name: "Compact" }).click();
    await expect(atlas.getByText("Paused", { exact: true })).toBeVisible();
    await expect(atlas.getByText("62%")).toBeVisible();
    await expect(atlas.getByRole("button", { name: "Resume" })).toBeVisible();
    await expect(atlas.getByRole("heading", { name: "Temperatures" })).toBeHidden();
    const show = atlas.getByRole("button", { name: "Show details, Atlas" });
    if (width === 390) await expect(show).toHaveCSS("min-height", "44px");

    await show.press("Space");
    let hide = atlas.getByRole("button", { name: "Hide details, Atlas" });
    await expect(hide).toBeFocused();
    await expect(hide).toHaveCSS("outline-style", "solid");
    await expect(atlas.getByRole("heading", { name: "Temperatures" })).toBeVisible();
    await core.getByRole("button", { name: "Show details, Core One" }).click();
    await expect(core.getByRole("heading", { name: "Temperatures" })).toBeVisible();
    await expect(hide).toHaveAttribute("aria-expanded", "true");

    await page.getByRole("checkbox", { name: "Hide offline" }).check();
    await expect(core).toHaveCount(0);
    await mode.getByRole("button", { name: "Cards" }).click();
    await expect(hide).toHaveCount(0);
    await mode.getByRole("button", { name: "Compact" }).click();
    await page.getByRole("checkbox", { name: "Hide offline" }).uncheck();
    await expect(core.getByRole("button", { name: "Hide details, Core One" })).toHaveAttribute("aria-expanded", "true");
    hide = atlas.getByRole("button", { name: "Hide details, Atlas" });
    await hide.press("Enter");
    await expect(show).toBeFocused();
    await expect(atlas.getByRole("heading", { name: "Temperatures" })).toBeHidden();
    expect(controls).toEqual([]);
  });
}

test("Settings changes the default; the Printers page only changes this visit", async ({ page }) => {
  let saved = "cards";
  const writes: string[] = [];
  await page.route("**/api/printers/display-preference", (route) => {
    if (route.request().method() === "PUT") {
      saved = route.request().postDataJSON().default_view;
      writes.push(saved);
      return route.fulfill({ status: 204 });
    }
    return route.fulfill({ json: { default_view: saved } });
  });
  await simulatedFleet(page);
  const mode = page.getByRole("group", { name: "Fleet view" });
  const cards = mode.getByRole("button", { name: "Cards" });
  const compact = mode.getByRole("button", { name: "Compact" });
  const detail = page.getByRole("button", { name: "Show details, Atlas" });
  await expect(cards).toHaveAttribute("aria-pressed", "true");

  await page.goto("/settings?category=printers");
  await page.getByRole("button", { name: "Default view: Cards" }).click();
  const chooser = page.getByRole("dialog", { name: "Default view" });
  await chooser.getByRole("button", { name: "Compact" }).click();
  await expect(chooser).toBeHidden();
  await expect(page.getByRole("button", { name: "Default view: Compact" })).toBeFocused();
  expect(writes).toEqual(["compact"]);

  await page.goto("/");
  await expect(compact).toHaveAttribute("aria-pressed", "true");
  await detail.click();
  await page.getByRole("button", { name: "Add printer" }).click();
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("button", { name: "Hide details, Atlas" })).toBeVisible();
  await cards.click();
  await expect(cards).toHaveAttribute("aria-pressed", "true");
  await page.reload();
  await expect(compact).toHaveAttribute("aria-pressed", "true");
  await expect(detail).toHaveAttribute("aria-expanded", "false");
  expect(writes).toEqual(["compact"]);
});
