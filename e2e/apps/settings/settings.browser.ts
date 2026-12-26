import { expect, test } from "@playwright/test";
import { releaseManifest } from "../../release-document";
import { openSettings } from "./fixture";

test("Learn more is a keyboard-focusable chip in both the card and its phone popover", async ({ page }) => {
  await openSettings(page);
  const appearance = page.getByRole("region", { name: "Appearance" });
  const more = appearance.getByRole("button", { name: "Learn more" });
  await expect(more).toHaveCSS("text-decoration-line", "none");
  await expect(more).toHaveCSS("border-radius", "999px");
  await page.setViewportSize({ width: 390, height: 844 });
  await appearance.getByRole("button", { name: "Help for Theme" }).press("Enter");
  await page.keyboard.press("Tab");
  await expect(more.last()).toBeFocused();
  await expect(more.last()).toHaveCSS("outline-width", "2px");
  await expect(more.last()).toHaveCSS("outline-offset", "2px");
  await expect(more.last()).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Enter");
  await expect(page.getByRole("tooltip")).toHaveCount(0);
});

test("description popovers are mutually exclusive and dismiss without operating a setting", async ({ page }) => {
  const unexpected = await openSettings(page, "admin");
  const theme = page.getByRole("button", { name: "Help for Theme" });
  const signIn = page.getByRole("button", { name: "Help for Require sign-in" });
  await expect(page.getByRole("button", { name: "Set up HTTPS" })).toHaveCount(0);
  const tip = page.getByRole("tooltip");
  await theme.press("Enter");
  await expect(tip).toBeInViewport({ ratio: 1 });
  await expect(tip).toHaveAttribute("id", (await theme.getAttribute("aria-describedby")) ?? "");
  await signIn.click();
  await expect(tip).toHaveCount(1);
  await expect(tip).toHaveAttribute("id", (await signIn.getAttribute("aria-describedby")) ?? "");
  await page.keyboard.press("Escape");
  await expect(tip).toHaveCount(0);
  await page.setViewportSize({ width: 390, height: 844 });
  await theme.click();
  await expect(tip).toBeInViewport({ ratio: 1 });
  await page.getByRole("heading", { name: "Appearance" }).click();
  await expect(tip).toHaveCount(0);
  await expect(page.getByRole("switch", { name: "Require sign-in" })).toBeChecked();
  expect(unexpected).toEqual([]);
});

test("Settings keeps platform categories without contributors and never probes Storage as a Member", async ({
  page,
}) => {
  const unexpected = await openSettings(page);
  expect((await releaseManifest(page)).apps.map(({ id }) => id)).toEqual(["settings"]);
  const categories = page.getByRole("navigation", { name: "Settings categories" });
  await expect(categories.getByRole("link")).toHaveText(["General", "Storage"]);
  await expect(categories.getByRole("link", { name: "General" })).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("navigation", { name: "Main" })).toHaveCount(0);
  await expect(page.getByRole("switch", { name: "Require sign-in" })).toHaveCount(0);
  await categories.getByRole("link", { name: "Storage" }).press("Enter");
  await expect(page.getByText(/Only a workshop Admin can manage/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Check all" })).toHaveCount(0);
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

test("a provider removal in progress stays open through Escape and a click outside", async ({ page }) => {
  const anthropic = {
    id: "8f0c7c56-0f47-4c3a-9f61-3a3f7f4fd001",
    kind: "anthropic",
    address: null,
    confirmed_host: null,
    has_key: true,
    shared: false,
    updated_at: "2026-12-19T10:00:00Z",
  };
  // No provider is contacted: the list and the removal are answered here.
  let providers = [anthropic];
  await page.route("**/api/ai/providers", (route) => {
    expect(route.request().method()).toBe("GET");
    return route.fulfill({ json: { providers, keeps_keys: true } });
  });
  let finish = () => {};
  const removing = new Promise<void>((resolve) => {
    finish = resolve;
  });
  const removals: string[] = [];
  await page.route(`**/api/ai/providers/${anthropic.id}`, async (route) => {
    removals.push(route.request().method());
    await removing;
    providers = [];
    await route.fulfill({ status: 204 });
  });
  const unexpected = await openSettings(page, "admin", "invoice-ai");
  await page.getByRole("button", { name: /^Anthropic/ }).click();
  await page.getByRole("button", { name: "Remove provider" }).click();
  const dialog = page.getByRole("alertdialog", { name: "Remove Anthropic?" });
  await dialog.getByRole("button", { name: "Remove provider" }).click();
  await expect(dialog.getByRole("button", { name: "Removing…" })).toBeVisible();

  await page.keyboard.press("Escape");
  await expect(dialog).toBeVisible();
  await page.mouse.click(5, 5);
  await expect(dialog).toBeVisible();

  finish();
  await expect(dialog).toBeHidden();
  await expect(page.getByText(/No AI provider is connected/)).toBeVisible();
  expect(removals).toEqual(["DELETE"]);
  expect(unexpected).toEqual([]);
});
