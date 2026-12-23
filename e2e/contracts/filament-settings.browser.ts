import { expect } from "@playwright/test";
import { test } from "./fixture";
import { categories } from "./settings-assertions";

const exact = { exact: true };

test("Settings mounts Filament's advertised contribution only on opening its category", async ({ host }) => {
  const { page } = host;
  await host.openSettings();
  const nav = categories(page);
  await expect(nav.getByRole("link")).toHaveText(["General", "Filament"]);
  const contribution = page.locator("filament-settings");
  await expect(contribution).toHaveCount(0);
  await nav.getByRole("link", { name: "Filament", ...exact }).click();
  const clients = contribution.getByRole("heading", { name: "Filament API clients", ...exact });
  await expect(clients).toBeVisible();
  await nav.getByRole("link", { name: "General", ...exact }).click();
  await expect(clients).toBeHidden();
  await expect(contribution).toHaveCount(1);
});

test("an installed Filament contribution reports when its settings capabilities are unavailable", async ({ host }) => {
  const { page, prefix } = host;
  // Spoolman and invoice settings are absent in this fixture. Deny the one remaining capability.
  await page.route(`**${prefix}/contributions/api/filament/clients`, (route) => route.fulfill({ status: 404 }));
  await host.openSettings();
  const nav = categories(page);
  await nav.getByRole("link", { name: "Filament", ...exact }).click();
  await expect(page.getByRole("status").filter({ hasText: "Filament settings are not available here." })).toBeVisible();
  await expect(nav.getByRole("link")).toHaveText(["General"]);
  await expect(page.locator("filament-settings")).toHaveCount(1);
});
