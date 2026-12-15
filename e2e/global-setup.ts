import { chromium, expect, type FullConfig } from "@playwright/test";
import { setupCode } from "./sign-in";

/**
 * Sets the sandbox workshop up once, before any test signs in: the first person enters the setup
 * code the server printed in its log and the name they chose (ADR 0004). Tests then sign in as
 * that profile.
 */
export default async function globalSetup(config: FullConfig) {
  const baseURL = config.projects[0].use.baseURL;
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ baseURL });
    // The workshop is open until sign-in is required; then only a profile gets in.
    await page.goto("/settings");
    await page.getByRole("switch", { name: "Require sign-in" }).click();
    await expect(page.getByRole("switch", { name: "Require sign-in" })).toBeChecked();
    await page.goto("/login");
    await expect(page.getByRole("heading", { name: "Set up this workshop" })).toBeVisible();
    await page.getByRole("textbox", { name: "Setup code" }).fill(setupCode());
    await page.getByRole("textbox", { name: "Your name" }).fill("Ada");
    await page.getByRole("button", { name: "Set up with Sandbox" }).click();
    await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
  } finally {
    await browser.close();
  }
}
