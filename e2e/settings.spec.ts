import { expect, type Page, test } from "@playwright/test";
import { signIn } from "./sign-in";

function categories(page: Page) {
  return page.getByRole("navigation", { name: "Settings categories" });
}

test("sign-in returns to the requested Settings category and reload keeps it selected", async ({ page }) => {
  await page.goto("/settings?category=projects");
  await expect(page.getByRole("heading", { name: "Sign in" })).toBeVisible();
  expect(new URL(page.url()).searchParams.get("next")).toBe("/settings?category=projects");
  await page.getByRole("link", { name: "Continue with Sandbox" }).click();
  const projects = categories(page).getByRole("link", { name: "Projects" });
  await expect(projects).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("region", { name: "Storage locations" })).toBeVisible();
  await page.reload();
  await expect(projects).toHaveAttribute("aria-current", "page");
});

for (const [width, scheme] of [
  [390, "light"],
  [1356, "dark"],
] as const) {
  test(`Settings categories work with the keyboard at ${width}px in ${scheme}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.emulateMedia({ colorScheme: scheme });
    await signIn(page);
    await page.goto("/settings");
    const nav = categories(page);
    const workshop = nav.getByRole("link", { name: "Workshop" });
    const filament = nav.getByRole("link", { name: "Filament" });
    const projects = nav.getByRole("link", { name: "Projects" });
    await expect(workshop).toHaveAttribute("aria-current", "page");
    await expect(nav).toHaveCSS("color-scheme", scheme);
    const theme = page.getByRole("radiogroup", { name: "Theme" });
    const chosen = theme.getByText("System", { exact: true });
    const accent = scheme === "light" ? "rgb(46, 52, 64)" : "rgb(230, 233, 238)";
    await expect(chosen).toHaveCSS("border-color", accent);
    await expect(chosen).toHaveCSS("border-width", "2px");
    await workshop.focus();
    await page.keyboard.press("Tab");
    await expect(filament).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(filament).toHaveAttribute("aria-current", "page");
    await expect(page.getByRole("heading", { name: "Spoolman-compatible API" })).toBeVisible();
    await expect(theme).toBeHidden();
    await page.keyboard.press("Tab");
    await expect(projects).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(projects).toHaveAttribute("aria-current", "page");

    const storage = await page.getByRole("heading", { name: "Storage locations" }).boundingBox();
    const discover = await page.getByRole("heading", { name: "Discover search" }).boundingBox();
    if (!storage || !discover) throw new Error("The Projects controls were not laid out");
    if (width === 390) expect(discover.y).toBeGreaterThan(storage.y);
    else expect(discover.x).toBeGreaterThan(storage.x);
    await page.goBack();
    await expect(filament).toHaveAttribute("aria-current", "page");
    await expect(filament).toBeFocused();
  });
}

test("Back and Forward pause a storage dialog without losing the draft or trapping focus", async ({ page }) => {
  await signIn(page);
  await page.goto("/settings");
  const nav = categories(page);
  await nav.getByRole("link", { name: "Projects" }).click();
  const library = page.getByRole("group", { name: "Workshop Library" });
  const manage = library.getByRole("button", { name: "Manage" });
  await manage.click();
  const dialog = page.getByRole("dialog", { name: "Manage Workshop Library" });
  const name = dialog.getByRole("textbox", { name: "Name", exact: true });
  await name.fill("Unsubmitted location");

  await page.goBack();
  await expect(dialog).toBeHidden();
  const workshop = nav.getByRole("link", { name: "Workshop" });
  await expect(workshop).toHaveAttribute("aria-current", "page");
  await expect(workshop).toBeFocused();

  await page.goForward();
  await expect(dialog).toBeVisible();
  await expect(name).toHaveValue("Unsubmitted location");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(manage).toBeFocused();
});

test("an unavailable Projects service leaves the Workshop category usable on a phone", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await signIn(page);
  let refuse = () => {};
  const pending = new Promise<void>((resolve) => {
    refuse = resolve;
  });
  await page.route("**/api/projects/**/settings", async (route) => {
    await pending;
    await route.fulfill({ status: 503 });
  });
  await page.goto("/settings");
  const nav = categories(page);
  const projects = nav.getByRole("link", { name: "Projects" });
  await projects.press("Enter");
  await expect(projects).toBeFocused();
  refuse();
  await expect(projects).toBeHidden();
  const workshop = nav.getByRole("link", { name: "Workshop" });
  await expect(workshop).toHaveAttribute("aria-current", "page");
  await expect(workshop).toBeFocused();
  await expect(page.getByText("Projects settings are not available here.")).toBeVisible();
  await expect(page.getByRole("radiogroup", { name: "Theme" })).toBeVisible();
});
