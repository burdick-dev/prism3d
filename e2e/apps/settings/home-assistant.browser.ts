import { expect, test } from "@playwright/test";
import { expectSettingsEditor } from "../../settings-card";
import { openSettings } from "./fixture";

const assistantPath = "/api/settings/home-assistant";
const assistantUrl = "https://ha.example";
const assistantRevision = "3bc29d45-203f-4007-af83-60937e6a1753";
const checkedAt = "2026-01-10T12:00:00Z";
const connected = { state: "connected", checked_at: checkedAt };

test("Home Assistant keeps one card from setup through a failed save, retry and edit", async ({ page }) => {
  const checking = Promise.withResolvers<void>();
  const url = `https://${"workshop".repeat(6)}.example`;
  let state: "unavailable" | "ready" | "saved" = "unavailable";
  await page.route(`**${assistantPath}`, async (route) => {
    if (route.request().method() === "PUT") {
      await checking.promise;
      if (state === "unavailable") return route.fulfill({ status: 503, json: { code: "unavailable" } });
      state = "saved";
    }
    return route.fulfill({
      json:
        state === "saved"
          ? { url, token_saved: true, revision: assistantRevision, status: connected }
          : { url: null, token_saved: false },
    });
  });
  const unexpected = await openSettings(page, "admin", "climate");
  const card = page.getByRole("region", { name: "Home Assistant" });
  const address = card.getByRole("textbox", { name: "Home Assistant URL" });
  const token = card.getByLabel("Access token", { exact: true });
  const save = card.getByRole("button", { name: "Test and save" });
  await expectSettingsEditor(card, address, 20);
  await card.getByRole("button", { name: "Learn more" }).press("Tab");
  await expect(address).toBeFocused();
  await expect(address).toHaveCSS("outline-width", "2px");
  await expect(address).toHaveCSS("outline-offset", "2px");
  await address.fill(url);
  await token.fill("fixture");
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ colorScheme: "dark" });
  await expect(card).toHaveCSS("color-scheme", "dark");
  try {
    await save.click();
    await expect(card.getByRole("button", { name: "Checking…" })).toBeDisabled();
    await expectSettingsEditor(card, token, 16);
  } finally {
    checking.resolve();
  }
  await expect(card.getByRole("alert")).toHaveAttribute("data-error", "unavailable");
  await expectSettingsEditor(card, address, 16);
  state = "ready";
  await save.click();
  await card.getByRole("button", { name: "Edit connection" }).click();
  await expect(address).toHaveValue(url);
  await expect(token).toHaveCount(0);
  await expectSettingsEditor(card, address, 16);
  expect(unexpected).toEqual([]);
});

test("a saved Home Assistant connection shows neither the URL nor a token field before Edit", async ({ page }) => {
  await page.setViewportSize({ width: 1356, height: 900 });
  await page.route(`**${assistantPath}`, (route) => {
    expect(route.request().method()).toBe("GET");
    return route.fulfill({
      json: { url: assistantUrl, token_saved: true, revision: assistantRevision, status: connected },
    });
  });
  const unexpected = await openSettings(page, "admin", "climate");
  const assistant = page.getByRole("region", { name: "Home Assistant" });
  await expect(assistant.getByText("Connected", { exact: true })).toBeVisible();
  await expect(assistant.getByText(assistantUrl)).toHaveCount(0);
  await expect(assistant.getByLabel("Access token", { exact: true })).toHaveCount(0);

  await assistant.getByRole("button", { name: "Edit connection" }).click();
  const address = assistant.getByRole("textbox", { name: "Home Assistant URL" });
  await expect(address).toHaveValue(assistantUrl);
  await expect(address).toBeFocused();
  await expect(assistant.getByLabel("Access token", { exact: true })).toHaveCount(0);
  await assistant.getByRole("button", { name: "Replace token" }).click();
  await expect(assistant.getByLabel("New access token", { exact: true })).toHaveValue("");
  await assistant.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(assistant.getByText("Connected", { exact: true })).toBeVisible();
  await expect(assistant.getByText(assistantUrl)).toHaveCount(0);
  await expect(assistant.getByLabel("New access token", { exact: true })).toHaveCount(0);
  expect(unexpected).toEqual([]);
});

test("on a dark phone a saved Home Assistant connection can recover without editing", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ colorScheme: "dark" });
  let state = "connected";
  const tests: unknown[] = [];
  await page.route(`**${assistantPath}`, (route) => {
    expect(route.request().method()).toBe("GET");
    return route.fulfill({
      json: {
        url: assistantUrl,
        token_saved: true,
        revision: assistantRevision,
        status: { state, checked_at: checkedAt, disconnected_at: checkedAt },
      },
    });
  });
  await page.route(`**${assistantPath}/test`, (route) => {
    expect(route.request().method()).toBe("POST");
    tests.push(route.request().postDataJSON());
    state = "connected";
    return route.fulfill({ status: 204 });
  });

  await page.clock.install({ time: new Date("2026-01-10T12:02:00Z") });
  const unexpected = await openSettings(page, "admin", "climate");
  const assistant = page.getByRole("region", { name: "Home Assistant" });
  await expect(assistant.getByText("Connected", { exact: true })).toBeVisible();
  await expect(assistant).toHaveCSS("color-scheme", "dark");
  state = "disconnected";
  await page.clock.fastForward(30_000);
  await expect(assistant.getByText("Disconnected", { exact: true })).toBeVisible();
  await expect(assistant.getByText(assistantUrl)).toBeVisible();
  await expect(assistant.getByLabel("Access token", { exact: true })).toHaveCount(0);

  await assistant.getByRole("button", { name: "Try now" }).click();
  await expect(assistant.getByText("Connected", { exact: true })).toBeVisible();
  await expect(assistant.getByText(assistantUrl)).toHaveCount(0);
  expect(tests).toEqual([{ url: assistantUrl }]);
  expect(unexpected).toEqual([]);
});

test("the removal dialog keeps both actions visible as the inset narrows on a phone", async ({ page }) => {
  await page.route(`**${assistantPath}`, (route) =>
    route.fulfill({ json: { url: assistantUrl, token_saved: true, revision: assistantRevision, status: connected } }),
  );
  const unexpected = await openSettings(page, "admin", "climate");
  const remove = page.getByRole("button", { name: "Remove connection", exact: true });
  await remove.click();
  const dialog = page.getByRole("alertdialog", { name: "Remove connection?" });
  const heading = dialog.getByRole("heading");
  await expect(heading).toBeFocused();
  for (const [width, inset] of [
    [1356, 20],
    [390, 16],
  ] as const) {
    await page.setViewportSize({ width, height: 844 });
    const outer = await dialog.boundingBox();
    const inner = await heading.boundingBox();
    if (!outer || !inner) throw new Error("Expected a visible confirmation dialog and heading");
    expect(inner.x - outer.x).toBe(inset + 1);
    expect(outer.width - inner.width).toBe(2 * (inset + 1));
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeInViewport({ ratio: 1 });
    await expect(dialog.getByRole("button", { name: "Remove connection" })).toBeInViewport({ ratio: 1 });
    expect(await dialog.evaluate((node) => node.scrollWidth <= node.clientWidth)).toBe(true);
  }
  await page.keyboard.press("Escape");
  await expect(remove).toBeFocused();
  expect(unexpected).toEqual([]);
});

test("removing Home Assistant requires a new confirmation after its saved token changes", async ({ page }) => {
  const replacement = "9de6f1c0-94d6-4896-9be5-566636c5bda1";
  let revision: string | null = assistantRevision;
  const removed: (string | null)[] = [];
  await page.route(
    (url) => url.pathname === assistantPath,
    (route) => {
      const request = route.request();
      if (request.method() !== "DELETE") {
        expect(request.method()).toBe("GET");
        return route.fulfill({
          json: revision
            ? { url: assistantUrl, token_saved: true, status: connected, revision }
            : { url: null, token_saved: false },
        });
      }
      expect(request.postData()).toBeNull();
      const confirmed = new URL(request.url()).searchParams.get("revision");
      removed.push(confirmed);
      if (confirmed !== revision) {
        return route.fulfill({
          status: 409,
          json: {
            code: "home_assistant_connection_changed",
            error: "The saved Home Assistant connection changed. Reload settings and try again.",
          },
        });
      }
      revision = null;
      return route.fulfill({ status: 204 });
    },
  );
  const unexpected = await openSettings(page, "admin", "climate");
  const assistant = page.getByRole("region", { name: "Home Assistant" });
  const remove = assistant.getByRole("button", { name: "Remove connection", exact: true });
  const dialog = page.getByRole("alertdialog", { name: "Remove connection?" });
  const confirm = dialog.getByRole("button", { name: "Remove connection", exact: true });
  await remove.click();
  revision = replacement;
  await confirm.click();
  await expect(dialog).toBeHidden();
  await expect(assistant.getByRole("alert")).toHaveAttribute("data-error", "home_assistant_connection_changed");
  await expect(assistant.getByText("Connected", { exact: true })).toBeVisible();
  expect(removed).toEqual([assistantRevision]);

  await remove.click();
  await confirm.click();
  await expect(assistant.getByRole("textbox", { name: "Home Assistant URL" })).toBeVisible();
  expect(removed).toEqual([assistantRevision, replacement]);
  expect(unexpected).toEqual([]);
});
