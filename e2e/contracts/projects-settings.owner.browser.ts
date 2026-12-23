import { expect } from "@playwright/test";
import { test } from "./fixture";
import { guardContributionRequests } from "./settings-assertions";

test("Discover tests the saved key and requires Replace before accepting another one", async ({ host }) => {
  const { page, prefix } = host;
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
        checked_at: Date.parse("2026-01-10T12:00:00Z") / 1000,
        connection_error: null,
      },
    ],
    credentials_available: true,
    communities: [],
  };
  const path = `${prefix}/contributions/api/projects/discover`;
  const unexpected = await guardContributionRequests(page);
  const tests: unknown[] = [];
  await page.route(`${path}/settings`, (route) => {
    expect(route.request().method()).toBe("GET");
    return route.fulfill({ json: settings });
  });
  await page.route(`${path}/test`, (route) => {
    expect(route.request().method()).toBe("POST");
    tests.push(route.request().postDataJSON());
    return route.fulfill({ status: 204 });
  });

  await host.openSettings("projects");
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
  expect(tests).toEqual([{ provider: "brave" }]);
  expect(unexpected).toEqual([]);
});
