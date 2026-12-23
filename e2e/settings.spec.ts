import { expect, type Locator, type Page, test } from "@playwright/test";
import { replaceSource, withDryer } from "./place-sensors";
import { required } from "./required";
import { signIn } from "./sign-in";

function categories(page: Page) {
  return page.getByRole("navigation", { name: "Settings categories" });
}

async function cardBox(card: Locator) {
  const box = await card.boundingBox();
  if (!box) throw new Error("The settings card was not laid out");
  return box;
}

function settingsCards(page: Page, names: readonly string[]) {
  return names.map((name) =>
    page.locator(".settings-card, .settings-page-card, .project-storage, .discover-community-panel").filter({
      has: page.getByRole("heading", { name, exact: true }),
    }),
  );
}

async function expectPacked(cards: Locator[]) {
  await expect(async () => {
    const [first, second, ...rest] = await Promise.all(cards.map(cardBox));
    const left = required(first, "a first settings card");
    const right = required(second, "a second settings card");
    expect(right.x).toBeGreaterThan(left.x);
    expect(right.y).toBe(left.y);
    const columns = [left, right];
    for (const card of rest) {
      columns.sort((a, b) => a.y + a.height - (b.y + b.height) || a.x - b.x);
      const shorter = required(columns[0], "a shorter column");
      expect(card.x).toBe(shorter.x);
      expect(Math.abs(card.y - (shorter.y + shorter.height) - 20)).toBeLessThan(1);
      columns[0] = card;
    }
  }).toPass({ timeout: 3000 });
}

async function expectStacked(cards: Locator[]) {
  await expect(async () => {
    const stacked = await Promise.all(cards.map(cardBox));
    for (const [index, card] of stacked.entries()) {
      expect(card.x).toBe(required(stacked[0], "a first settings card").x);
      const above = stacked[index - 1];
      if (above) expect(card.y).toBeGreaterThan(above.y + above.height);
    }
  }).toPass({ timeout: 3000 });
}

test("General settings fill the shorter column and stack on a phone", async ({ page }) => {
  await page.setViewportSize({ width: 1356, height: 844 });
  await signIn(page);
  await page.goto("/settings");
  await expect(page.locator("settings-page")).toBeVisible();
  await expect(page.getByRole("switch", { name: "Require sign-in" })).toBeVisible();
  const cards = settingsCards(page, [
    "Sign-in",
    "Appearance",
    "People",
    "Home Assistant",
    "AI providers",
    "Connected accounts",
    "Network",
  ]);

  await expect(page.getByRole("textbox", { name: "Home Assistant URL" })).toBeVisible();
  await expect(
    page.getByRole("region", { name: "Home Assistant" }).getByRole("button", { name: "Test and save" }),
  ).toBeVisible();
  await expectPacked(cards);

  await page.setViewportSize({ width: 390, height: 844 });
  await expectStacked(cards);
});

// Keep the real installation change in the same worker as the empty card
// layout check. Remove the temporary place and connection before returning.
test("General links a dryer across devices and rejects an old Home Assistant source", async ({ page }) => {
  await signIn(page);
  await withDryer(page, "bundled", (binding) => replaceSource(page, binding));
});

test("when Network's stale tailnet read moves an address, the open Filament allowlist catches up", async ({ page }) => {
  await signIn(page);
  const finishCheck = Promise.withResolvers<void>();
  let updated = false;
  const previous = "100.64.12.1";
  const current = "100.64.12.2";
  await page.route("**/api/filament/tailscale", async (route) => {
    await finishCheck.promise;
    updated = true;
    await route.fulfill({
      json: {
        connection: {
          kind: "access_token",
          saved_at: "2026-01-01T00:00:00Z",
          tailnet: "fixture",
          read_at: "2026-01-02T00:00:00Z",
          read_failure: null,
          devices: 1,
        },
      },
    });
  });
  await page.route("**/api/filament/spoolman/addresses", (route) =>
    route.fulfill({
      json: {
        addresses: [
          {
            id: "fixture",
            name: "Bench printer",
            network: updated ? current : previous,
            created_at: "2026-01-01T00:00:00Z",
            last_request_at: null,
            tailnet_device: "bench",
          },
        ],
      },
    }),
  );
  await page.goto("/settings?category=filament");
  const allowlist = page.getByRole("region", { name: "Spoolman-compatible API" });
  try {
    await expect(allowlist.getByText(previous, { exact: true })).toBeVisible();
  } finally {
    finishCheck.resolve();
  }
  await expect(allowlist.getByText(current, { exact: true })).toBeVisible();
  await expect(allowlist.getByText(previous, { exact: true })).toHaveCount(0);
});

for (const [category, names] of [
  ["Printers", ["Fleet display", "Cameras view", "Streaming overlays", "Print history"]],
  ["Filament", ["Filament API clients", "Spoolman-compatible API", "Model for reading invoices"]],
] as const) {
  test(`${category} settings share the desktop columns and stack on a phone`, async ({ page }) => {
    await page.setViewportSize({ width: 1356, height: 844 });
    await signIn(page);
    await page.goto("/settings");
    await categories(page).getByRole("link", { name: category }).click();
    const cards = settingsCards(page, names);
    await expectPacked(cards);
    await page.setViewportSize({ width: 390, height: 844 });
    await expectStacked(cards);
  });
}

test("an Admin's print history threshold survives a reload", async ({ page }) => {
  await signIn(page);
  await page.goto("/settings?category=printers");
  const card = page.getByRole("region", { name: "Print history" });
  const choice = card.getByRole("combobox", { name: "Record a print at" });
  await expect(card.getByText("Workshop", { exact: true })).toBeVisible();
  await expect(choice).toHaveValue("first_flow");
  const path = "/api/printers/recording-policy";
  const saved = page.waitForResponse(
    (response) => new URL(response.url()).pathname === path && response.request().method() === "PUT",
  );
  await choice.selectOption({ label: "Printer acceptance" });
  const response = await saved;
  expect(response.ok()).toBe(true);
  const { revision } = await response.json();
  try {
    await page.reload();
    await expect(choice).toHaveValue("acceptance");
  } finally {
    const restored = await page.request.put(path, { data: { threshold: "first_flow", revision } });
    expect(restored.ok()).toBe(true);
  }
});

test("Library packs each card separately after Discover settings load", async ({ page }) => {
  await page.setViewportSize({ width: 1356, height: 844 });
  await signIn(page);
  let release = () => {};
  const pending = new Promise<void>((resolve) => {
    release = resolve;
  });
  await page.route("**/api/projects/discover/settings", async (route) => {
    await pending;
    await route.continue();
  });
  await page.goto("/settings?category=projects");
  await expect(page.getByText("Loading Discover settings…")).toBeVisible();
  release();
  const cards = settingsCards(page, [
    "Storage locations",
    "Search providers",
    "Discover communities",
    "Connected accounts",
    "Project configuration",
  ]);
  await expectPacked(cards);
  await page.setViewportSize({ width: 390, height: 844 });
  await expectStacked(cards);
});

test("an existing Projects settings URL returns to Library after sign-in and reload", async ({ page }) => {
  await page.goto("/settings?category=projects");
  await expect(page.getByRole("heading", { name: "Sign in" })).toBeVisible();
  expect(new URL(page.url()).searchParams.get("next")).toBe("/settings?category=projects");
  await page.getByRole("link", { name: "Continue with Sandbox" }).click();
  const library = categories(page).getByRole("link", { name: "Library" });
  await expect(library).toHaveAttribute("aria-current", "page");
  await expect(page.getByRole("region", { name: "Storage locations" })).toBeVisible();
  await page.reload();
  await expect(library).toHaveAttribute("aria-current", "page");
});

for (const [width, scheme, accent, axis] of [
  [390, "light", "rgb(46, 52, 64)", "y"],
  [1356, "dark", "rgb(230, 233, 238)", "x"],
] as const) {
  test(`Settings categories work with the keyboard at ${width}px in ${scheme}`, async ({ page }) => {
    await page.setViewportSize({ width, height: 844 });
    await page.emulateMedia({ colorScheme: scheme });
    await signIn(page);
    await page.goto("/settings");
    const nav = categories(page);
    const general = nav.getByRole("link", { name: "General" });
    const printers = nav.getByRole("link", { name: "Printers" });
    const filament = nav.getByRole("link", { name: "Filament" });
    const library = nav.getByRole("link", { name: "Library" });
    const listed = () =>
      nav
        .getByRole("link")
        .evaluateAll((links: HTMLAnchorElement[]) =>
          links.map((link) => new URL(link.href).searchParams.get("category")),
        );
    await expect.poll(listed).toEqual([null, "printers", "filament", "projects"]);
    await expect(general).toHaveAttribute("aria-current", "page");
    await expect(nav).toHaveCSS("color-scheme", scheme);
    const theme = page.getByRole("radiogroup", { name: "Theme" });
    const chosen = theme.getByText("System", { exact: true });
    await expect(chosen).toHaveCSS("border-color", accent);
    await expect(chosen).toHaveCSS("border-width", "2px");
    await general.focus();
    await page.keyboard.press("Tab");
    await expect(printers).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(filament).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(filament).toHaveAttribute("aria-current", "page");
    await expect(page.getByRole("heading", { name: "Spoolman-compatible API" })).toBeVisible();
    await expect(theme).toBeHidden();
    await page.keyboard.press("Tab");
    await expect(library).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(library).toHaveAttribute("aria-current", "page");

    const storageHeading = page.getByRole("heading", { name: "Storage locations" });
    const discoverHeading = page.getByRole("heading", { name: "Search providers" });
    await expect(storageHeading).toBeVisible();
    await expect(discoverHeading).toBeVisible();
    const storage = await storageHeading.boundingBox();
    const discover = await discoverHeading.boundingBox();
    if (!storage || !discover) throw new Error("The Library settings were not laid out");
    expect(discover[axis]).toBeGreaterThan(storage[axis]);
    await page.goBack();
    await expect(filament).toHaveAttribute("aria-current", "page");
    await expect(filament).toBeFocused();
  });
}

test("Back and Forward pause a storage dialog without losing the draft or trapping focus", async ({ page }) => {
  await signIn(page);
  await page.goto("/settings");
  const nav = categories(page);
  await nav.getByRole("link", { name: "Library" }).click();
  const library = page.getByRole("group", { name: "Workshop Library" });
  const manage = library.getByRole("button", { name: "Manage" });
  await manage.click();
  const dialog = page.getByRole("dialog", { name: "Manage Workshop Library" });
  const name = dialog.getByRole("textbox", { name: "Name", exact: true });
  await name.fill("Unsubmitted location");

  await page.goBack();
  await expect(dialog).toBeHidden();
  const general = nav.getByRole("link", { name: "General" });
  await expect(general).toHaveAttribute("aria-current", "page");
  await expect(general).toBeFocused();

  await page.goForward();
  await expect(dialog).toBeVisible();
  await expect(name).toHaveValue("Unsubmitted location");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(manage).toBeFocused();
});

test("an unavailable Projects service leaves General settings usable on a phone", async ({ page }) => {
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
  const library = nav.getByRole("link", { name: "Library" });
  await library.press("Enter");
  await expect(library).toBeFocused();
  refuse();
  await expect(library).toBeHidden();
  const general = nav.getByRole("link", { name: "General" });
  await expect(general).toHaveAttribute("aria-current", "page");
  await expect(general).toBeFocused();
  await expect(page.getByText("Library settings are not available here.")).toBeVisible();
  await expect(page.getByRole("radiogroup", { name: "Theme" })).toBeVisible();
  await page.getByRole("button", { name: "Menu" }).click();
  const main = page.getByRole("navigation", { name: "Main" });
  await expect(main.getByRole("link", { name: "Library" })).toHaveAttribute("href", "/library");
  await expect(main.getByRole("link", { name: "Workspace" })).toHaveAttribute("href", "/workspace");
});
