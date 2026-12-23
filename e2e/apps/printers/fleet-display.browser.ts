import { expect, type Page, test } from "@playwright/test";
import { card, controlsPath, displayPath, printer, scope, workshopApi } from "./workshop-fixture";

const atlas = printer("atlas", "Atlas", { job_state: "paused", job_name: "bracket.3mf", job_progress: 0.62 });
const core = printer("core", "Core One", { status: "unavailable" });
const fleet = () => [atlas, core];

function layout(page: Page, name: "Cards" | "Compact") {
  return page.getByRole("group", { name: "Fleet view" }).getByRole("button", { name, exact: true });
}

function details(page: Page, name: string) {
  const own = card(page, name);
  return {
    show: own.getByRole("button", { name: `Show details, ${name}` }),
    hide: own.getByRole("button", { name: `Hide details, ${name}` }),
    readings: own.getByRole("heading", { name: "Temperatures" }),
  };
}

for (const width of [1280, 390]) {
  test.describe(`${width}px`, () => {
    test.use({ viewport: { width, height: 844 } });

    test("Compact keeps disclosures independent across filters and layouts without operating printers", async ({
      page,
    }) => {
      const controls: unknown[] = [];
      await workshopApi(page, fleet);
      await page.route(controlsPath, (route) => {
        controls.push(route.request().postDataJSON());
        return route.fulfill({ status: 409 });
      });
      await page.goto("/");
      const atlasCard = card(page, "Atlas");
      const atlasDetails = details(page, "Atlas");
      const coreDetails = details(page, "Core One");
      await expect(atlasDetails.readings).toBeVisible();
      await layout(page, "Compact").click();
      await expect(atlasCard.getByText("Paused", { exact: true })).toBeVisible();
      await expect(atlasCard.getByText("62%", { exact: true })).toBeVisible();
      await expect(atlasCard.getByRole("button", { name: "Resume" })).toBeVisible();
      await expect(atlasDetails.readings).toBeHidden();
      if (width === 390) await expect(atlasDetails.show).toHaveCSS("min-height", "44px");
      await atlasDetails.show.press("Space");
      await expect(atlasDetails.hide).toBeFocused();
      await expect(atlasDetails.hide).toHaveCSS("outline-style", "solid");
      await expect(atlasDetails.readings).toBeVisible();
      await coreDetails.show.click();
      await expect(coreDetails.readings).toBeVisible();
      await expect(atlasDetails.hide).toHaveAttribute("aria-expanded", "true");

      const offline = page.getByRole("checkbox", { name: "Hide offline" });
      await offline.check();
      await expect(card(page, "Core One")).toHaveCount(0);
      await layout(page, "Cards").click();
      await expect(atlasDetails.hide).toBeVisible();
      await layout(page, "Compact").click();
      await offline.uncheck();
      await expect(coreDetails.hide).toHaveAttribute("aria-expanded", "true");
      await atlasDetails.hide.press("Enter");
      await expect(atlasDetails.show).toBeFocused();
      await expect(atlasDetails.readings).toBeHidden();
      expect(controls).toEqual([]);
    });

    test("Cards can compact one printer with the keyboard without changing the fleet layout", async ({ page }) => {
      await workshopApi(page, fleet);
      await page.goto("/");
      const atlasCard = card(page, "Atlas");
      const { show, hide, readings } = details(page, "Atlas");
      await expect(readings).toBeVisible();
      const expanded = await atlasCard.boundingBox();
      if (!expanded) throw new Error("Atlas is not laid out");
      if (width === 390) await expect(hide).toHaveCSS("min-height", "44px");
      await hide.press("Space");
      await expect(show).toBeFocused();
      await expect(show).toHaveCSS("outline-width", "2px");
      await expect(show).toHaveAttribute("aria-expanded", "false");
      await expect(readings).toBeHidden();
      await expect.poll(async () => (await atlasCard.boundingBox())?.height).toBeLessThan(expanded.height);
      await expect(details(page, "Core One").readings).toBeVisible();
      await expect(layout(page, "Cards")).toHaveAttribute("aria-pressed", "true");
      await expect(atlasCard.getByText("62%", { exact: true })).toBeVisible();
      await expect(atlasCard.getByRole("button", { name: "Resume" })).toBeVisible();
      await show.press("Enter");
      await expect(hide).toBeFocused();
      await expect(readings).toBeVisible();
    });
  });
}

test("the profile's default returns on reload; visiting Add does not clear temporary disclosures", async ({ page }) => {
  await workshopApi(page, fleet, { layout: "compact" });
  const preferenceWrites: unknown[] = [];
  await page.route(displayPath, (route) => {
    if (route.request().method() === "PUT") preferenceWrites.push(route.request().postDataJSON());
    return route.fallback();
  });
  await page.goto("/");
  const { show, hide } = details(page, "Atlas");
  await expect(layout(page, "Compact")).toHaveAttribute("aria-pressed", "true");
  await show.click();
  await page.getByRole("button", { name: "Add printer" }).click();
  await page.getByRole("button", { name: "Cancel" }).click();
  await expect(hide).toBeVisible();
  await layout(page, "Cards").click();
  await expect(layout(page, "Cards")).toHaveAttribute("aria-pressed", "true");
  await page.reload();
  await expect(layout(page, "Compact")).toHaveAttribute("aria-pressed", "true");
  await expect(show).toHaveAttribute("aria-expanded", "false");
  expect(preferenceWrites).toEqual([]);
});

test("restoring a mounted fleet rereads the default and resets the disclosures but not search", async ({ page }) => {
  await workshopApi(page, fleet);
  let saved = "compact";
  await page.route(displayPath, (route) => route.fulfill({ json: { default_view: saved, profile_scope: scope } }));
  await page.goto("/");
  const { show, hide } = details(page, "Atlas");
  await expect(layout(page, "Compact")).toHaveAttribute("aria-pressed", "true");
  await show.click();
  const search = page.getByRole("textbox", { name: "Find a printer" });
  await search.fill("Atlas");
  await layout(page, "Cards").click();
  await hide.click();
  await expect(show).toBeVisible();
  await page.getByRole("group", { name: "Fleet view" }).getByRole("button", { name: "Cameras" }).click();

  // Exercise the browser event without relying on Chromium's back/forward cache eligibility.
  saved = "cards";
  await page.evaluate(() => window.dispatchEvent(new PageTransitionEvent("pageshow", { persisted: true })));
  await expect(layout(page, "Cards")).toHaveAttribute("aria-pressed", "true");
  await expect(hide).toHaveAttribute("aria-expanded", "true");
  await expect(search).toHaveValue("Atlas");
  await layout(page, "Compact").click();
  await expect(show).toHaveAttribute("aria-expanded", "false");
});

test("search reaches offline printers and clearing it restores the selected status", async ({ page }) => {
  await workshopApi(page, fleet);
  await page.goto("/");
  const attention = page.getByRole("button", { name: "Needs attention: 1", exact: true });
  await attention.click();
  await expect(card(page, "Atlas")).toBeVisible();
  await expect(card(page, "Core One")).toHaveCount(0);
  const search = page.getByRole("textbox", { name: "Find a printer" });
  await search.fill("Core");
  await expect(card(page, "Core One")).toBeVisible();
  await expect(card(page, "Atlas")).toHaveCount(0);
  await page.getByRole("button", { name: "Clear search" }).click();
  await expect(search).toBeFocused();
  await expect(attention).toHaveAttribute("aria-pressed", "true");
  await expect(card(page, "Atlas")).toBeVisible();
});
