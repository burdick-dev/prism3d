import { expect, type Locator, type Page, test } from "@playwright/test";
import { printerFixture, snapmakerU1 } from "./printer-fixture";
import { destinations } from "./shell-navigation";
import { signIn } from "./sign-in";

async function longFleet(page: Page) {
  const printers = Array.from({ length: 24 }, (_, index) =>
    printerFixture({
      id: String(index),
      name: `Printer ${String(index + 1).padStart(2, "0")}`,
      model: snapmakerU1,
      status: "connected",
      job_state: index < 12 ? "printing" : "standby",
    }),
  );
  await page.route("**/api/printers", (route) => route.fulfill({ json: printers }));
  await page.route("**/api/printers/events", (route) => route.abort());
  await signIn(page);
  await expect(page.getByRole("article")).toHaveCount(24);
}

async function bounds(locator: Locator) {
  const rect = await locator.boundingBox();
  if (!rect) throw new Error("Expected a visible control");
  return rect;
}

test("a verified grant change reloads the page and discards the previous editor", async ({ page }) => {
  await signIn(page);
  await page.getByRole("button", { name: "Add printer" }).first().click();
  await page.getByLabel("Printer name").fill("Private draft");
  const access = await (await page.request.get("/api/session/permissions")).json();
  await page.route("**/api/session/permissions", (route) =>
    route.fulfill({ json: { ...access, version: access.version + 1 } }),
  );
  const reloaded = page.waitForEvent("framenavigated", (frame) => frame === page.mainFrame());
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await reloaded;
  await expect(page.getByRole("heading", { name: "Printers", exact: true })).toBeVisible();
  await expect(page.getByLabel("Printer name")).toHaveCount(0);
});

test("the sidebar stays put and can reclaim width without changing the fleet", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await longFleet(page);
  const writes: string[] = [];
  page.on("request", (request) => {
    if (new URL(request.url()).pathname.startsWith("/api/printers") && request.method() !== "GET") {
      writes.push(request.url());
    }
  });
  await page.getByRole("button", { name: "Printing: 12" }).click();
  const nav = page.getByRole("navigation", { name: "Main" });
  const printers = nav.getByRole("link", { name: "Printers" });
  const sidebar = page.getByRole("complementary");
  const logo = sidebar.locator(".sidebar-mark");
  const logoTop = (await bounds(logo)).y;
  const expandedX = (await bounds(page.getByRole("main"))).x;
  const before = await bounds(printers);
  const scroll = await page.evaluate(() => {
    window.scrollTo(0, 350);
    return window.scrollY;
  });
  expect(scroll).toBeGreaterThan(0);
  expect(Math.abs((await bounds(printers)).y - before.y)).toBeLessThan(1);

  const collapse = page.getByRole("button", { name: "Collapse sidebar" });
  const toggleTop = (await bounds(collapse)).y;
  expect(720 - toggleTop).toBeLessThan(72);
  // The expanded rail spells the control out and needs no tooltip for it.
  await expect(collapse.getByText("Collapse sidebar", { exact: true })).toBeVisible();
  await expect(collapse.getByRole("tooltip")).toHaveCount(0);
  const github = sidebar.getByRole("link", { name: "Prism3D on GitHub" });
  await expect(github).toHaveAttribute("href", "https://github.com/burdick-dev/prism3d");
  expect((await bounds(github)).y).toBeLessThan(toggleTop);
  await github.hover();
  const help = sidebar.getByRole("tooltip", { name: "Prism3D on GitHub" });
  await expect(help).toBeInViewport({ ratio: 1 });
  await collapse.hover();
  await expect(help).toBeHidden();
  await collapse.press("Enter");
  const expand = page.getByRole("button", { name: "Expand sidebar" });
  await expect(expand).toBeFocused();
  await expect(github).toBeHidden();
  expect((await bounds(expand)).y).toBe(toggleTop);
  expect((await bounds(logo)).y).toBe(logoTop);
  expect(await page.evaluate(() => window.scrollY)).toBe(scroll);
  expect((await bounds(page.getByRole("main"))).x).toBeLessThan(expandedX);
  await expect(page.getByRole("button", { name: "Printing: 12" })).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("article")).toHaveCount(12);
  await expect(printers).toHaveAttribute("aria-current", "page");

  await printers.focus();
  await expect(printers).toBeFocused();
  await expect(printers).toHaveCSS("outline-style", "solid");
  const label = nav.getByRole("tooltip", { name: "Printers" });
  await expect(label).toBeInViewport({ ratio: 1 });
  // Position alone would not catch a tooltip clipped by the sidebar's scroll container.
  expect(
    await label.evaluate((node) => {
      const { x, y, width, height } = node.getBoundingClientRect();
      return node.contains(document.elementFromPoint(x + width / 2, y + height / 2));
    }),
  ).toBe(true);
  await page.keyboard.press("Escape");
  await expect(label).toBeHidden();
  const library = nav.getByRole("link", { name: "Library" });
  await library.hover();
  await expect(nav.getByRole("tooltip", { name: "Library" })).toBeVisible();
  expect(writes).toEqual([]);
});

test("a short window can reach every rail link, and the rail survives reload and app navigation", async ({ page }) => {
  await page.setViewportSize({ width: 960, height: 210 });
  await page.emulateMedia({ colorScheme: "dark" });
  await signIn(page);
  const nav = page.getByRole("navigation", { name: "Main" });
  const logo = page.getByRole("complementary").locator(".sidebar-mark");
  const expand = page.getByRole("button", { name: "Expand sidebar" });
  await page.getByRole("button", { name: "Collapse sidebar" }).click();
  await page.reload();
  await expect(expand).toBeVisible();
  await expect(nav).toHaveCSS("color-scheme", "dark");
  const toggleTop = (await bounds(expand)).y;
  const logoTop = (await bounds(logo)).y;
  expect(210 - toggleTop).toBeLessThan(72);
  await nav.getByRole("link", { name: "Printers" }).focus();
  for (const name of ["Filament", "Library", "Workspace", "Production"]) {
    await page.keyboard.press("Tab");
    const link = nav.getByRole("link", { name });
    await expect(link).toBeFocused();
    await expect(link).toBeInViewport({ ratio: 1 });
    const tip = nav.getByRole("tooltip", { name });
    await expect(tip).toBeInViewport({ ratio: 1 });
    const control = await bounds(link);
    await expect
      .poll(async () => {
        const label = await bounds(tip);
        return Math.abs(label.y + label.height / 2 - (control.y + control.height / 2));
      })
      .toBeLessThan(1);
  }
  await page.keyboard.press("Tab");
  await expect(expand).toBeFocused();
  const label = page.getByRole("tooltip", { name: "Expand sidebar" });
  await expect(label).toBeInViewport({ ratio: 1 });
  await page.keyboard.press("Escape");
  await expect(label).toBeHidden();
  await expect(expand).toBeFocused();
  expect((await bounds(expand)).y).toBe(toggleTop);
  expect((await bounds(logo)).y).toBe(logoTop);
  await page.keyboard.press("Shift+Tab");
  await expect(nav.getByRole("link", { name: "Production" })).toBeFocused();
  await expect(page.getByRole("link", { name: "Settings" })).toHaveCount(0);
  await nav.getByRole("link", { name: "Library" }).click();
  await expect(nav.getByRole("link", { name: "Library" })).toHaveAttribute("aria-current", "page");
  await expect(expand).toBeVisible();
  await expand.click();
  await page.reload();
  await expect(page.getByRole("button", { name: "Collapse sidebar" })).toBeVisible();
});

test("desktop Help and About use the inactive sidebar color until selected or opened", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await signIn(page);
  const sidebar = page.getByRole("complementary");
  const about = sidebar.getByRole("button", { name: "About Prism3D" });
  const help = sidebar.getByRole("link", { name: "Help", exact: true });
  const settings = sidebar.getByRole("link", { name: "Settings" });
  const printers = sidebar.getByRole("link", { name: "Printers", exact: true });
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme });
    await expect(sidebar).toHaveCSS("color-scheme", colorScheme);
    await expect(printers).toHaveAttribute("aria-current", "page");
    const idle = await settings.evaluate((node) => getComputedStyle(node).color);
    const active = await printers.evaluate((node) => getComputedStyle(node).color);
    expect(active).not.toBe(idle);
    await expect(help).toHaveCSS("color", idle);
    await expect(help).toHaveCSS("font-weight", await settings.evaluate((node) => getComputedStyle(node).fontWeight));
    await expect(about).toHaveCSS("color", idle);
    await about.press("Enter");
    await expect(about).toHaveCSS("color", active);
    await expect(about.locator("svg")).toHaveCSS("color", active);
    await about.press("Escape");
    await expect(about).toHaveCSS("color", idle);
    await help.press("Enter");
    await expect(help).toHaveAttribute("aria-current", "page");
    await expect(help).toHaveCSS("color", active);
    await expect(help.locator("svg")).toHaveCSS("color", active);
    await expect(printers).toHaveCSS("color", idle);
    await printers.press("Enter");
  }
});

test("desktop Help sits between About and Settings and expanding the rail restores the selection", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await signIn(page);
  const sidebar = page.getByRole("complementary");
  const nav = sidebar.getByRole("navigation", { name: "Main" });
  const about = sidebar.getByRole("button", { name: "About Prism3D" });
  const settings = sidebar.getByRole("link", { name: "Settings" });
  const collapse = sidebar.getByRole("button", { name: "Collapse sidebar" });
  const expand = sidebar.getByRole("button", { name: "Expand sidebar" });
  await expect.poll(() => destinations(nav)).toEqual(["/", "/filament", "/library", "/workspace", "/production"]);
  const help = sidebar.getByRole("link", { name: "Help", exact: true });
  await expect(help).toHaveAttribute("href", "/help");
  const aboutRow = await bounds(about);
  const helpRow = await bounds(help);
  expect(aboutRow.height).toBe(44);
  expect(helpRow.height).toBe(40);
  expect(helpRow.y - (aboutRow.y + aboutRow.height)).toBe(2);
  expect(helpRow.y).toBeLessThan((await bounds(settings)).y);
  expect((await bounds(settings)).y).toBeLessThan((await bounds(collapse)).y);
  await expect(settings).toHaveCSS("min-height", "44px");

  await settings.click();
  await expect(settings).toHaveAttribute("aria-current", "page");
  await collapse.press("Enter");
  await expect(expand).toBeFocused();
  await expect(settings).toHaveCount(0);
  await expect(help).toHaveCount(0);
  await expect(nav.locator('[aria-current="page"]')).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
  await expand.press("Enter");
  await expect(settings).toHaveAttribute("aria-current", "page");
});

test("About stays reachable in a short window without trapping focus", async ({ page }) => {
  await page.setViewportSize({ width: 960, height: 240 });
  await page.emulateMedia({ colorScheme: "dark" });
  await signIn(page);
  const about = page.getByRole("button", { name: "About Prism3D" });
  const report = page.getByRole("link", { name: /^Report an issue/ });
  const license = page.getByRole("link", { name: /^License, AGPL-3.0-or-later/ });
  const panel = page.getByRole("region", { name: "About Prism3D" });
  const help = page.getByRole("link", { name: "Help", exact: true });
  const close = page.getByRole("button", { name: "Close", exact: true });
  const github = page.getByRole("link", { name: "Prism3D on GitHub" });
  const settings = page.getByRole("link", { name: "Settings" });
  const collapse = page.getByRole("button", { name: "Collapse sidebar" });
  const toggleTop = (await bounds(collapse)).y;

  await about.press("Enter");
  await expect(about).toBeFocused();
  await expect(about).toBeInViewport({ ratio: 1 });
  expect((await bounds(panel)).y).toBeLessThan((await bounds(about)).y);
  await expect(report).toHaveAttribute("href", "https://github.com/burdick-dev/prism3d/issues/new/choose");
  await expect(report).toHaveAttribute("rel", "noreferrer");
  await expect(page.getByRole("link", { name: /^Release notes/ })).toBeHidden();

  for (const control of [report, license, close, github, help, settings, collapse]) {
    await page.keyboard.press("Tab");
    await expect(control).toBeFocused();
    await expect(control).toBeInViewport({ ratio: 1 });
    await expect(control).toHaveCSS("outline-style", "solid");
  }
  expect((await bounds(collapse)).y).toBe(toggleTop);

  await close.focus();
  await page.keyboard.press("Escape");
  await expect(about).toBeFocused();
  await expect(about).toBeInViewport({ ratio: 1 });
  await expect(report).toBeHidden();
});

test("the phone menu remains reachable while scrolling and dismisses without shifting the page", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 620 });
  await longFleet(page);
  const menu = page.getByRole("button", { name: "Menu", exact: true });
  const close = page.getByRole("button", { name: "Close", exact: true });
  await expect(page.getByRole("button", { name: "Collapse sidebar" })).toBeHidden();
  await expect(page.getByRole("button", { name: "About Prism3D" })).toBeHidden();
  await expect(page.getByRole("link", { name: "Help", exact: true })).toBeHidden();
  await expect(page.getByRole("link", { name: "Prism3D on GitHub" })).toBeHidden();
  const before = await bounds(menu);
  await page.getByRole("article").last().scrollIntoViewIfNeeded();
  const scrolled = await page.evaluate(() => window.scrollY);
  expect(scrolled).toBeGreaterThan(0);
  expect((await bounds(menu)).y).toBe(before.y);

  const nav = page.getByRole("navigation", { name: "Main" });
  await expect(nav).toBeHidden();
  await menu.press("Enter");
  await expect(close).toBeFocused();
  await expect
    .poll(() => destinations(nav))
    .toEqual(["/", "/filament", "/library", "/workspace", "/production", "/settings", "/help"]);
  // The open menu spells each destination out, not only its icon.
  for (const name of ["Printers", "Filament", "Library", "Workspace", "Production", "Settings", "Help"]) {
    await expect(nav.getByRole("link", { name, exact: true }).getByText(name, { exact: true })).toBeVisible();
  }
  await expect(nav.getByRole("link", { name: "Printers" })).toHaveAttribute("aria-current", "page");
  await page.keyboard.press("Tab");
  await expect(nav.getByRole("link", { name: "Printers" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(nav).toBeHidden();
  await expect(menu).toBeFocused();

  await menu.click();
  await page.keyboard.press("Tab");
  await expect(nav.getByRole("link", { name: "Printers" })).toBeFocused();
  await page.mouse.click(2, 600);
  await expect(nav).toBeHidden();
  await expect(menu).toBeFocused();
  expect(await page.evaluate(() => window.scrollY)).toBe(scrolled);

  await menu.press("Enter");
  await nav.getByRole("link", { name: "Settings" }).focus();
  await page.keyboard.press("Tab");
  await expect(nav.getByRole("link", { name: "Help" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(nav).toBeHidden();
  const main = page.getByRole("main");
  await expect(main.getByRole("link", { name: "Timelapses" })).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(main.getByRole("button", { name: "Add printer" })).toBeFocused();

  await menu.click();
  await nav.getByRole("link", { name: "Filament" }).click();
  await expect(page.getByRole("heading", { name: "Filament", exact: true })).toBeVisible();
  await expect(menu).toHaveAttribute("aria-expanded", "false");
});

test("changing to desktop closes an open phone menu without changing the rail preference", async ({ page }) => {
  const desktop = { width: 1280, height: 720 };
  const phone = { width: 390, height: 620 };
  await page.setViewportSize(desktop);
  await signIn(page);
  await page.getByRole("button", { name: "Collapse sidebar" }).click();
  await page.setViewportSize(phone);
  await page.getByRole("button", { name: "Menu", exact: true }).click();
  const nav = page.getByRole("navigation", { name: "Main" });
  await expect(nav).toBeVisible();
  const settings = nav.getByRole("link", { name: "Settings" });
  await settings.focus();
  await expect(settings).toBeFocused();

  await page.setViewportSize(desktop);
  await expect(page.getByRole("button", { name: "Expand sidebar" })).toBeFocused();
  await expect(page.getByRole("button", { name: "Menu", exact: true, includeHidden: true })).toHaveAttribute(
    "aria-expanded",
    "false",
  );
  await page.setViewportSize(phone);
  await expect(nav).toBeHidden();
});

test("the sidebar still works when the browser denies access to storage", async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.addInitScript(() => {
    Object.defineProperty(window, "localStorage", {
      get() {
        throw new DOMException("Storage denied", "SecurityError");
      },
    });
  });
  await signIn(page);
  const collapse = page.getByRole("button", { name: "Collapse sidebar" });
  await collapse.click();
  await expect(page.getByRole("button", { name: "Expand sidebar" })).toBeVisible();
  await page.reload();
  await expect(collapse).toBeVisible();
});
