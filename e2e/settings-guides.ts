import { expect, type Page } from "@playwright/test";
import { onlyAppOrigin } from "./help-network";

/** The workshop and standalone Filament both supply General Help through the release. */
export async function checkSettingsGuides(page: Page) {
  const check = await onlyAppOrigin(page);
  const panel = page.getByRole("dialog", { name: "Help" });
  for (const [name, href, section] of [
    ["Set up HTTPS", "/help/help/https-address", "why-are-passkeys-missing"],
    ["Tailscale guide", "/help/help/tailscale", "pick-a-device-by-name"],
  ] as const) {
    const trigger = page.getByRole("button", { name });
    await trigger.press("Enter");
    await expect(panel.getByRole("link", { name: "Open in Help" })).toHaveAttribute("href", href);
    await expect(panel.getByRole("article").locator(`#${section}`)).toBeVisible();
    await panel.getByRole("button", { name: "Close help" }).click();
    await expect(trigger).toBeFocused();
  }
  check();
}
