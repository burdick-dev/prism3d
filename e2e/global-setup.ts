import { chromium, expect, type FullConfig } from "@playwright/test";
import { setupCode } from "./sign-in";

/**
 * Sets the sandbox workshop up once, before any test signs in: the first person enters the setup
 * code the server printed in its log and the name they chose (ADR 0004). Tests then sign in as
 * that profile.
 */
export default async function globalSetup(config: FullConfig) {
  const baseURL = config.projects[0].use.baseURL;
  // Read before anything changes: this throws unless the sandbox's own stack is running.
  const code = setupCode();
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ baseURL });
    // The first person sets up while the workshop is still open, then requires sign-in: only
    // someone signed in can close it. Only the sandbox offers the Sandbox provider, so nothing is
    // switched on anywhere else.
    await page.goto("/login");
    await expect(page.getByRole("heading", { name: "Set up this workshop" })).toBeVisible();
    await page.getByRole("textbox", { name: "Setup code" }).fill(code);
    await page.getByRole("textbox", { name: "Your name" }).fill("Ada");
    await page.getByRole("button", { name: "Set up with Sandbox" }).click();
    await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
    // This is the only point before parallel tests where sign-in is optional
    // and we have a signed-in profile. Both Projects gates must accept it.
    await page.getByRole("link", { name: "Workspace", exact: true }).click();
    await expect(page.getByRole("link", { name: "My Designs" })).toBeVisible();
    await page.getByRole("link", { name: "Library", exact: true }).click();
    await expect(page.getByRole("heading", { name: "No saved projects yet" })).toBeVisible();
    await page.getByRole("link", { name: "Discover", exact: true }).click();
    await expect(page.getByRole("heading", { name: "Discover needs a search provider" })).toBeVisible();
    await page.goto("/settings?category=projects");
    await expect(page.getByRole("heading", { name: "Search providers" })).toBeVisible();

    // Visiting optional settings anonymously must not force sign-in or show profile controls.
    const guest = await browser.newPage({ baseURL });
    await guest.goto("/projects/library");
    await expect(guest.getByText(/Library requires sign-in/)).toBeVisible();
    await expect(guest.getByRole("link", { name: "Continue with Sandbox" })).toBeVisible();
    await guest.getByRole("link", { name: "Back to workshop" }).click();
    await expect(guest.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
    await guest.getByRole("link", { name: "Library", exact: true }).click();
    await expect(guest.getByText(/Library requires sign-in/)).toBeVisible();
    expect(new URL(guest.url()).searchParams.get("next")).toBe("/library");
    expect((await guest.request.get("/api/projects/library")).status()).toBe(401);
    expect((await guest.request.get("/api/connected-accounts/prusa")).status()).toBe(401);
    expect((await guest.request.get("/api/printers/prusa-connect")).status()).toBe(401);
    await guest.goto("/settings?category=projects");
    await expect(guest.getByText("Library settings are not available here.")).toBeVisible();
    await expect(guest.getByRole("heading", { name: "Appearance" })).toBeVisible();
    await guest.close();

    await page.goto("/settings");
    await page.getByRole("switch", { name: "Require sign-in" }).click();
    await expect(page.getByRole("switch", { name: "Require sign-in" })).toBeChecked();
  } finally {
    await browser.close();
  }
}
