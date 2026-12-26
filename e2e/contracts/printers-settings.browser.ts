import { expect } from "@playwright/test";
import { test } from "./fixture";
import { categories } from "./settings-assertions";

const exact = { exact: true };

test("Settings places Printers accounts in General and retains the Printers pane when overlays opens", async ({
  host,
}) => {
  const { page, prefix } = host;
  const path = `${prefix}/contributions/settings`;
  await host.openSettings();
  const nav = categories(page);
  await expect(nav.getByRole("link")).toHaveText(["General", "Printers", "Storage"]);
  const accounts = page.getByRole("region", { name: "Connected accounts", ...exact });
  await expect(accounts.getByRole("group", { name: "Prusa Connect", ...exact })).toBeVisible();

  const contribution = page.locator("printers-settings");
  await expect(contribution).toHaveCount(0);
  await nav.getByRole("link", { name: "Printers", ...exact }).click();
  const display = contribution.getByRole("heading", { name: "Fleet display", ...exact });
  await expect(display).toBeVisible();
  const pane = page.locator("printers-streaming-overlays");
  await expect(pane).toHaveCount(0);
  await contribution.getByRole("link", { name: "Open streaming overlays", ...exact }).click();
  await expect(page).toHaveURL(`${path}?category=printers&view=overlays`);
  await expect(pane.getByRole("heading", { name: "Streaming overlays", ...exact })).toBeVisible();
  await expect(contribution).toHaveCount(1);
  await expect(display).toBeHidden();
  await pane.getByRole("link", { name: "Printers", ...exact }).click();
  await expect(page).toHaveURL(`${path}?category=printers`);
  await expect(display).toBeVisible();
});
