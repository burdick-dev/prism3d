import { expect, test } from "@playwright/test";
import { composedState } from "./composed-setup.config";
import { replaceSource, withDryer } from "./place-sensors";
import { expectDefaultLocalLibrary } from "./projects-release-storage";
import { openDiscoverSettings } from "./projects-settings";
import { releaseManifest } from "./release-document";
import { required } from "./required";
import { destinations } from "./shell-navigation";
import { expectLiveSlotSpool } from "./workshop-spool";

const admitted = test.extend({
  async storageState({ baseURL }, use) {
    if (baseURL !== `http://localhost:${process.env["PRISM3D_E2E_PORT"]}`) {
      throw new Error("The composed session belongs to its disposable Workshop sandbox.");
    }
    await use(JSON.parse(required(process.env[composedState], "the composed sandbox session")));
  },
});

test("one Host sign-in returns to a Library bookmark and opens the installed Workshop apps", async ({ page }) => {
  const bookmark = "/library/import?source=listing";
  await page.goto(bookmark);
  expect(new URL(page.url()).searchParams.get("next")).toBe(bookmark);
  await page.getByRole("link", { name: "Continue with Sandbox" }).click();
  await expect(page).toHaveURL(bookmark);
  await expect(page.getByRole("heading", { name: "Import 3MF" })).toBeVisible();
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual([
    "printers",
    "filament",
    "projects",
    "production",
    "settings",
  ]);

  const sidebar = page.getByRole("complementary");
  const nav = sidebar.getByRole("navigation", { name: "Main" });
  await expect.poll(() => destinations(nav)).toEqual(["/", "/filament", "/library", "/workspace", "/production"]);

  for (const [label, path, heading] of [
    ["Printers", "/", "Printers"],
    ["Filament", "/filament/spools", "Filament"],
    ["Library", "/library", "Library"],
    ["Workspace", "/workspace", "Workspace"],
    ["Production", "/production", "Production"],
    ["Settings", "/settings", "Settings"],
  ] as const) {
    const link = (label === "Settings" ? sidebar : nav).getByRole("link", { name: label, exact: true });
    await link.click();
    await expect(page).toHaveURL(path);
    await expect(link).toHaveAttribute("aria-current", "page");
    await expect(page.getByRole("main").getByRole("heading", { name: heading, exact: true })).toBeVisible();
  }
});

admitted("Printers follows the real Filament spool and receives its live weight update", async ({ page }) => {
  await expectLiveSlotSpool(page);
});

admitted("Host source settings link a real Filament dryer and reject a stale source", async ({ page }) => {
  await withDryer(page, "bundled", (binding) => replaceSource(page, binding));
});

admitted("Projects Discover opens its real contribution in Workshop Settings", async ({ page }) => {
  await page.goto("/library/discover");
  await openDiscoverSettings(page);
  await expect(page.getByRole("region", { name: "Storage locations" })).toBeVisible();
  await expectDefaultLocalLibrary(page);
});
