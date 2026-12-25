import { expect, test } from "@playwright/test";
import { onlyAppOrigin } from "./help-network";
import { signIn } from "./sign-in";

test("MyMiniFactory setup opens the installed Projects section inside Settings", async ({ page }) => {
  await signIn(page);
  const check = await onlyAppOrigin(page);
  await page.goto("/settings#connected-accounts");
  const account = page.getByRole("group", { name: "MyMiniFactory" });
  await account.getByRole("button", { name: "Open the setup guide" }).click();
  const panel = page.getByRole("dialog", { name: "Help" });
  await expect(panel.getByRole("link", { name: "Open in Help" })).toHaveAttribute(
    "href",
    "/help/projects/model-communities#enable-myminifactory-as-an-operator",
  );
  await expect(panel.locator("#enable-myminifactory-as-an-operator")).toBeInViewport();
  check();
});

test("Workshop Help links Home Assistant setup to Filament's installed Spoolman instructions", async ({ page }) => {
  await signIn(page);
  const check = await onlyAppOrigin(page);
  await page.goto("/help/settings/home-assistant-devices");
  const address = "/help/filament/spoolman-clients#home-assistant";
  await page.getByRole("article").locator(`a[href="${address}"]`).click();
  await expect(page).toHaveURL(address);
  await expect(page.getByRole("article").locator("#home-assistant")).toBeInViewport();
  check();
});
