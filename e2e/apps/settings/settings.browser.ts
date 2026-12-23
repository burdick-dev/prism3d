import { expect, type Page, test } from "@playwright/test";
import { releaseManifest } from "../../release-document";

async function openSettings(page: Page, role: "member" | "admin" = "member") {
  const unexpected: string[] = [];
  await page.context().route("**/api/**", async (route) => {
    const path = new URL(route.request().url()).pathname;
    if (route.request().method() === "GET" && path === "/api/session/permissions") {
      return route.fulfill({ json: { role, profile: "fixture", version: 1, printer_ids: null } });
    }
    if (route.request().method() === "GET" && path === "/api/people") {
      return route.fulfill({ json: { you: "fixture", people: [], invites: [] } });
    }
    unexpected.push(path);
    await route.abort();
  });
  await page.goto("/settings");
  await expect(page.getByRole("heading", { name: "Settings", exact: true })).toBeVisible();
  return unexpected;
}

test("the published Settings app lists only General without installed contributors", async ({ page }) => {
  const unexpected = await openSettings(page);
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["settings"]);
  const categories = page.getByRole("navigation", { name: "Settings categories" });
  await expect(categories.getByRole("link")).toHaveText(["General"]);
  await expect(categories.getByRole("link", { name: "General" })).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("navigation", { name: "Main" })).toHaveCount(0);
  await expect(page.getByRole("switch", { name: "Require sign-in" })).toHaveCount(0);
  expect(unexpected).toEqual([]);
});

test("the theme controls follow system, support keyboard selection and keep the saved theme on reload", async ({
  page,
}) => {
  const unexpected = await openSettings(page);
  const theme = page.getByRole("radiogroup", { name: "Theme" });
  const system = theme.getByRole("radio", { name: "System" });
  const light = theme.getByRole("radio", { name: "Light" });
  const dark = theme.getByRole("radio", { name: "Dark" });
  const canvas = page.locator("body");
  const main = page.getByRole("main");
  await expect(system).toBeChecked();
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(canvas).toHaveCSS("background-color", "rgb(31, 36, 44)");
  await expect(main).toHaveCSS("color", "rgb(236, 238, 241)");
  await light.click();
  await expect(canvas).toHaveCSS("background-color", "rgb(246, 241, 231)");
  await expect(main).toHaveCSS("color", "rgb(35, 38, 45)");
  await expect(theme).toHaveCSS("color-scheme", "light");
  await page.emulateMedia({ colorScheme: "light" });
  await light.press("ArrowRight");
  await expect(dark).toBeFocused();
  await expect(dark).toBeChecked();
  await expect(canvas).toHaveCSS("background-color", "rgb(31, 36, 44)");
  await expect(theme).toHaveCSS("color-scheme", "dark");
  await page.reload();
  await expect(dark).toBeChecked();
  await expect(canvas).toHaveCSS("background-color", "rgb(31, 36, 44)");
  await page.setViewportSize({ width: 390, height: 844 });
  await theme.scrollIntoViewIfNeeded();
  await expect(theme).toBeInViewport({ ratio: 1 });
  await system.click();
  await expect(canvas).toHaveCSS("background-color", "rgb(246, 241, 231)");
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(canvas).toHaveCSS("background-color", "rgb(31, 36, 44)");
  expect(unexpected).toEqual([]);
});

test("a refused sign-in policy write keeps the current switch state and retry survives reload", async ({ page }) => {
  let required = false;
  let acceptWrite = false;
  await page.route("**/api/identity-providers", (route) => route.fulfill({ json: [] }));
  await page.route("**/api/sign-in", (route) => route.fulfill({ json: { passkeys: true } }));
  await page.route("**/api/sign-in-policy", async (route) => {
    if (route.request().method() === "GET") return route.fulfill({ json: { required } });
    expect(route.request().method()).toBe("POST");
    expect(route.request().postDataJSON()).toEqual({ required: true });
    if (!acceptWrite) return route.fulfill({ status: 503, json: { code: "unavailable" } });
    required = true;
    return route.fulfill({ status: 204 });
  });
  const unexpected = await openSettings(page, "admin");
  const toggle = page.getByRole("switch", { name: "Require sign-in" });
  const refused = page.getByRole("alert").and(page.locator('[data-code="failed"]'));
  await expect(toggle).not.toBeChecked();
  await toggle.click();
  await expect(refused).toBeVisible();
  await expect(toggle).not.toBeChecked();
  acceptWrite = true;
  await toggle.click();
  await expect(refused).toHaveCount(0);
  await expect(toggle).toBeChecked();
  await page.reload();
  await expect(toggle).toBeChecked();
  expect(unexpected).toEqual([]);
});
