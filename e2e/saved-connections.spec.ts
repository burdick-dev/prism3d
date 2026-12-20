import { expect, test } from "@playwright/test";
import { signIn } from "./sign-in";

const assistantPath = "/api/settings/home-assistant";
const assistantUrl = "https://ha.example";
const checkedAt = "2026-01-10T12:00:00Z";

test("a saved Home Assistant connection shows neither the URL nor a token field before Edit", async ({ page }) => {
  await page.setViewportSize({ width: 1356, height: 900 });
  await page.route(`**${assistantPath}`, (route) =>
    route.fulfill({
      json: { url: assistantUrl, token_saved: true, status: { state: "connected", checked_at: checkedAt } },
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

test("Discover tests the saved key and requires Replace before accepting another one", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const settings = {
    providers: [
      {
        id: "brave",
        name: "Brave Search",
        key_url: "https://brave.example/key",
        terms_url: "https://brave.example/terms",
      },
    ],
    provider: "brave",
    has_api_key: true,
    key_needs_replacement: false,
    credentials_available: true,
    communities: [],
    status: { state: "connected", checked_at: checkedAt },
  };
  const tests: unknown[] = [];
  await page.route("**/api/projects/discover/settings", (route) => route.fulfill({ json: settings }));
  await page.route("**/api/projects/discover/test", (route) => {
    tests.push(route.request().postDataJSON());
    return route.fulfill({ status: 204 });
  });

  await signIn(page);
  await page.goto("/settings?category=projects");
  await expect(page.getByText("Brave Search", { exact: true })).toBeVisible();
  const key = page.getByLabel("Web search API key", { exact: true });
  await expect(key).toHaveCount(0);
  await page.getByRole("button", { name: "Test connection", exact: true }).click();
  await expect.poll(() => tests).toEqual([{ provider: "brave" }]);

  await page.getByRole("button", { name: "Edit connection", exact: true }).click();
  await expect(key).toHaveCount(0);
  await page.getByRole("button", { name: "Replace key", exact: true }).click();
  await expect(key).toHaveValue("");
  await page.getByRole("button", { name: "Keep saved key", exact: true }).click();
  await expect(key).toHaveCount(0);
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(page.getByText("Brave Search", { exact: true })).toBeVisible();
  await expect(key).toHaveCount(0);
});
