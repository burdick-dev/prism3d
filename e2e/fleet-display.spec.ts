import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

const profileScope = "67156da3-620e-499c-889b-8359d95ddd16";
const preferencePath = "**/api/printers/display-preference";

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
    await expect(hide).toBeVisible();
    await mode.getByRole("button", { name: "Compact" }).click();
    await page.getByRole("checkbox", { name: "Hide offline" }).uncheck();
    await expect(core.getByRole("button", { name: "Hide details, Core One" })).toHaveAttribute("aria-expanded", "true");
    hide = atlas.getByRole("button", { name: "Hide details, Atlas" });
    await hide.press("Enter");
    await expect(show).toBeFocused();
    await expect(atlas.getByRole("heading", { name: "Temperatures" })).toBeHidden();
    expect(controls).toEqual([]);
  });

  test(`Cards can compact one printer with the keyboard at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await simulatedFleet(page);
    const hide = page.getByRole("button", { name: "Hide details, Atlas" });
    const show = page.getByRole("button", { name: "Show details, Atlas" });
    const atlas = page.getByRole("article").filter({ has: page.getByRole("heading", { name: "Atlas", exact: true }) });
    const core = page
      .getByRole("article")
      .filter({ has: page.getByRole("heading", { name: "Core One", exact: true }) });
    const readings = atlas.getByRole("heading", { name: "Temperatures" });
    await expect(readings).toBeVisible();
    const expanded = await atlas.boundingBox();
    if (width === 390) await expect(hide).toHaveCSS("min-height", "44px");
    await hide.press("Space");
    await expect(show).toBeFocused();
    await expect(show).toHaveCSS("outline-width", "2px");
    await expect(show).toHaveAttribute("aria-expanded", "false");
    await expect(readings).toBeHidden();
    expect((await atlas.boundingBox())?.height ?? Infinity).toBeLessThan(expanded?.height ?? 0);
    await expect(core.getByRole("heading", { name: "Temperatures" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Cards", exact: true })).toHaveAttribute("aria-pressed", "true");
    await expect(atlas.getByText("62%")).toBeVisible();
    await expect(atlas.getByRole("button", { name: "Resume" })).toBeVisible();
    await show.press("Enter");
    await expect(hide).toBeFocused();
    await expect(readings).toBeVisible();
  });
}

test("Settings changes the default; the Printers page only changes this visit", async ({ page }) => {
  let saved = "cards";
  const writes: { default_view: string; profile_scope: string }[] = [];
  await page.route(preferencePath, (route) => {
    if (route.request().method() === "PUT") {
      const update = route.request().postDataJSON();
      saved = update.default_view;
      writes.push(update);
      return route.fulfill({ status: 204 });
    }
    return route.fulfill({ json: { default_view: saved, profile_scope: profileScope } });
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
  expect(writes).toEqual([{ default_view: "compact", profile_scope: profileScope }]);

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
  expect(writes).toEqual([{ default_view: "compact", profile_scope: profileScope }]);
});

test("restoring a mounted fleet rereads the default and clears disclosures in both layouts", async ({ page }) => {
  await page.route(preferencePath, (route) =>
    route.fulfill({ json: { default_view: "compact", profile_scope: profileScope } }),
  );
  await simulatedFleet(page);
  const mode = page.getByRole("group", { name: "Fleet view" });
  const show = page.getByRole("button", { name: "Show details, Atlas" });
  const hide = page.getByRole("button", { name: "Hide details, Atlas" });
  await show.click();
  await expect(hide).toBeVisible();
  const search = page.getByRole("textbox", { name: "Find a printer" });
  await search.fill("Atlas");
  await mode.getByRole("button", { name: "Cards" }).click();
  await hide.click();
  await expect(show).toBeVisible();

  // Exercise the browser event without relying on engine-specific eligibility for the back/forward cache.
  const reread = page.waitForResponse((response) => response.url().endsWith("/api/printers/display-preference"));
  await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true })));
  expect((await reread).ok()).toBe(true);
  await expect(mode.getByRole("button", { name: "Compact" })).toHaveAttribute("aria-pressed", "true");
  await expect(show).toHaveAttribute("aria-expanded", "false");
  await expect(search).toHaveValue("Atlas");
  await mode.getByRole("button", { name: "Cards" }).click();
  await expect(hide).toHaveAttribute("aria-expanded", "true");
});
