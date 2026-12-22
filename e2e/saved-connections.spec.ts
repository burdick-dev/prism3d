import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

const assistantPath = "/api/settings/home-assistant";
const assistantUrl = "https://ha.example";
const assistantRevision = "3bc29d45-203f-4007-af83-60937e6a1753";
const checkedAt = "2026-01-10T12:00:00Z";
const connected = { state: "connected", checked_at: checkedAt };

test("a saved Home Assistant connection shows neither the URL nor a token field before Edit", async ({ page }) => {
  await page.setViewportSize({ width: 1356, height: 900 });
  await page.route(`**${assistantPath}`, (route) =>
    route.fulfill({
      json: { url: assistantUrl, token_saved: true, revision: assistantRevision, status: connected },
    }),
  );
  await signIn(page);
  await page.goto("/settings");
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
});

test("on a dark phone a saved Home Assistant connection can recover without editing", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.emulateMedia({ colorScheme: "dark" });
  let state = "connected";
  const tests: unknown[] = [];
  await page.route(`**${assistantPath}`, (route) =>
    route.fulfill({
      json: {
        url: assistantUrl,
        token_saved: true,
        revision: assistantRevision,
        status: { state, checked_at: checkedAt, disconnected_at: checkedAt },
      },
    }),
  );
  await page.route(`**${assistantPath}/test`, (route) => {
    tests.push(route.request().postDataJSON());
    state = "connected";
    return route.fulfill({ status: 204 });
  });

  await signIn(page);
  await page.clock.install({ time: new Date("2026-01-10T12:02:00Z") });
  await page.goto("/settings");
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
        return route.fulfill({
          json: revision
            ? { url: assistantUrl, token_saved: true, status: connected, revision }
            : { url: null, token_saved: false },
        });
      }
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
  await signIn(page);
  await page.goto("/settings");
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
});

test("Discover tests the saved key and requires Replace before accepting another one", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const settings = {
    providers: [
      {
        id: "brave",
        name: "Brave Search",
        key_url: "https://brave.example/key",
        terms_url: "https://brave.example/terms",
        connection_revision: "1",
        has_api_key: true,
        key_needs_replacement: false,
        checked_at: Date.parse(checkedAt) / 1000,
        connection_error: null,
      },
    ],
    credentials_available: true,
    communities: [],
  };
  const tests: unknown[] = [];
  await page.route("**/api/projects/discover/settings", (route) => route.fulfill({ json: settings }));
  await page.route("**/api/projects/discover/test", (route) => {
    tests.push(route.request().postDataJSON());
    return route.fulfill({ status: 204 });
  });

  await signIn(page);
  await page.goto("/settings?category=projects");
  const brave = page.getByRole("group", { name: "Brave Search" });
  await expect(brave.getByText("Connected", { exact: true })).toBeVisible();
  await brave.getByRole("button", { name: "Manage" }).click();
  const dialog = page.getByRole("dialog", { name: /Brave Search/ });
  const key = page.getByLabel("API key", { exact: true });
  await expect(key).toHaveCount(0);
  await dialog.getByRole("button", { name: "Test connection", exact: true }).click();
  await expect.poll(() => tests).toEqual([{ provider: "brave" }]);

  await dialog.getByRole("button", { name: "Edit connection", exact: true }).click();
  await expect(key).toHaveCount(0);
  await dialog.getByRole("button", { name: "Replace key", exact: true }).click();
  await expect(key).toHaveValue("");
  await expect(key).toBeFocused();
  await dialog.getByRole("button", { name: "Keep saved key", exact: true }).click();
  await expect(key).toHaveCount(0);
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(brave.getByRole("button", { name: "Manage" })).toBeFocused();
  await expect(brave.getByText("Connected", { exact: true })).toBeVisible();
  await expect(key).toHaveCount(0);
});
