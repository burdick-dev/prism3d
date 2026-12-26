import { expect, type Page, test } from "@playwright/test";
import { openSettings } from "./fixture";

const checked = "2026-12-25T14:02:00Z";
const update = {
  version: "2026.12.0-alpha.2",
  notes: "https://github.com/burdick-dev/prism3d/releases/tag/v2026.12.0-alpha.2",
  upgrade: {
    breaking_changes: true,
    backup_required: true,
    supported_from: [],
    migration: "Fresh install only.",
    manual_steps: "Preserve your keys and install into a new database.",
    recovery: "Restore the old backup with the original version.",
  },
};

function consent(body: unknown) {
  return !!body && typeof body === "object" && "enabled" in body && body.enabled === true;
}

async function releases(page: Page) {
  let enabled = false;
  let result: { checked_at: string; stale: boolean; update: typeof update } | null = null;
  const writes: unknown[] = [];
  const external: string[] = [];
  await page.route("https://**", (route) => {
    external.push(route.request().url());
    return route.abort();
  });
  await page.route(/\/api\/settings\/release-updates(?:\/check)?$/, (route) => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    const body: unknown = request.method() === "GET" ? null : request.postDataJSON();
    if (request.method() !== "GET") writes.push([request.method(), path, body]);
    if (request.method() === "PUT") {
      enabled = consent(body);
      if (!enabled) result = null;
    }
    if (request.method() === "POST") result = { checked_at: checked, stale: false, update };
    return route.fulfill({ json: { enabled, installed: "2026.12.0-alpha.1", result } });
  });
  const unexpected = await openSettings(page, "admin");
  const card = page.getByRole("region", { name: "Release updates" });
  const toggle = card.getByRole("switch", { name: "Check for new releases" });
  return { card, toggle, writes, unexpected, external };
}

test("inline consent uses the keyboard and enabling alone never checks GitHub", async ({ page }) => {
  const { card, toggle, writes, unexpected, external } = await releases(page);
  await expect(toggle).not.toBeChecked();
  await toggle.press("Space");
  await expect(toggle).not.toBeChecked();
  await expect(card.getByRole("listitem")).toHaveCount(5);
  await page.keyboard.press("Tab");
  await expect(card.getByRole("button", { name: "Turn on" })).toBeFocused();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Enter");
  await expect(toggle).toBeFocused();
  await expect(card.getByRole("listitem")).toHaveCount(0);
  expect(writes).toEqual([]);
  await toggle.click();
  await card.getByRole("button", { name: "Turn on" }).click();
  await expect(toggle).toBeChecked();
  await page.reload();
  await expect(card.getByRole("button", { name: "Check now" })).toBeEnabled();
  expect(writes).toEqual([["PUT", "/api/settings/release-updates", { enabled: true }]]);
  expect(external).toEqual([]);
  expect(unexpected).toEqual([]);
});

test("on a phone, consent and advice fit the card and the notice expires without another request", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.clock.install({ time: new Date(checked) });
  const { card, toggle, writes, unexpected, external } = await releases(page);
  await toggle.click();
  const turnOn = card.getByRole("button", { name: "Turn on" });
  await expect(turnOn).toBeVisible();
  await expect(card.evaluate((node) => node.scrollWidth <= node.clientWidth)).resolves.toBe(true);
  await turnOn.click();
  await card.getByRole("button", { name: "Check now" }).click();
  const notes = card.getByRole("link", { name: "Release notes" });
  await expect(notes).toHaveAttribute("href", update.notes);
  await expect(notes).toHaveAttribute("target", "_blank");
  await expect(notes).toHaveAttribute("rel", "noopener noreferrer");
  await expect(card.getByText(update.upgrade.manual_steps)).toBeVisible();
  await expect(card.evaluate((node) => node.scrollWidth <= node.clientWidth)).resolves.toBe(true);
  await page.clock.fastForward(7 * 24 * 60 * 60 * 1000);
  await expect(card.locator('[data-state="stale"]')).toBeVisible();
  await expect(notes).toHaveCount(0);
  await expect(card.getByRole("listitem")).toHaveCount(0);
  await expect(card.getByRole("button", { name: "Check again" })).toBeEnabled();
  expect(writes).toEqual([
    ["PUT", "/api/settings/release-updates", { enabled: true }],
    ["POST", "/api/settings/release-updates/check", {}],
  ]);
  expect(external).toEqual([]);
  expect(unexpected).toEqual([]);
});
