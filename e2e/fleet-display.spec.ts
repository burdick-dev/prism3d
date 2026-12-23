import { expect, type Page, test } from "@playwright/test";
import { printerFixture, snapmakerU1 } from "./printer-fixture";
import { signIn } from "./sign-in";

const profileScope = "67156da3-620e-499c-889b-8359d95ddd16";
const preferencePath = "**/api/printers/display-preference";

async function simulatedFleet(page: Page) {
  const printer = { model: snapmakerU1, bed_temp: 60 };
  await page.route("**/api/printers", (route) =>
    route.fulfill({
      json: [
        printerFixture({
          ...printer,
          id: "atlas",
          name: "Atlas",
          status: "connected",
          job_state: "paused",
          job_name: "bracket.3mf",
          job_progress: 0.62,
        }),
        printerFixture({ ...printer, id: "core", name: "Core One", status: "unavailable", job_state: "standby" }),
      ],
    }),
  );
  await page.route("**/api/printers/events", (route) => route.abort());
  await signIn(page);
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
