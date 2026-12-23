import { expect } from "@playwright/test";
import { test } from "./fixture";
import { guardContributionRequests } from "./settings-assertions";

test("a failed printer lookup can be retried without reconnecting Prusa", async ({ host }) => {
  const { page, prefix } = host;
  const saved = {
    id: "28acbbdb-c76b-456e-baae-214028e1f124",
    name: "Home Prusa",
    revision: "1a0b64de-f8cb-4586-9a91-d5102d215b52",
    status: "connected",
    checked_at: "2026-12-20T12:00:00Z",
    printables_verified: false,
    prusa_connect_verified: false,
  };
  const scope = { id: saved.id, revision: saved.revision };
  const base = `${prefix}/contributions/api/connected-accounts/prusa`;
  const unexpected = await guardContributionRequests(page);
  const reconnects: string[] = [];
  await page.route(`${base}/connect`, (route) => {
    reconnects.push(route.request().method());
    return route.abort();
  });
  await page.route(base, (route) => {
    expect(route.request().method()).toBe("GET");
    return route.fulfill({ json: { enabled: true, connections: [saved] } });
  });
  let limited = true;
  const lookups: unknown[] = [];
  await page.route(`${base}/printers`, (route) => {
    expect(route.request().method()).toBe("POST");
    lookups.push(route.request().postDataJSON());
    if (limited) return route.fulfill({ status: 429 });
    return route.fulfill({
      json: {
        printers: [{ id: "p2", organization_id: "42", name: "Garage", model: "MK4S", online: false, state: null }],
        truncated: false,
      },
    });
  });
  await host.openSettings("general", "connected-accounts");
  const row = page.getByRole("group", { name: saved.name });
  const manage = row.getByRole("button", { name: "Manage" });
  await manage.click();
  const dialog = page.getByRole("dialog", { name: saved.name });
  await dialog.getByRole("button", { name: "Check for new printers" }).click();
  await expect(dialog.getByRole("alert")).toHaveAttribute("data-error", "limited");
  const retry = dialog.getByRole("button", { name: "Retry printer check" });
  await expect(retry).toBeVisible();
  expect(lookups).toEqual([scope]);
  limited = false;
  await retry.click();
  await dialog.getByRole("button", { name: "Review printers" }).click();
  await expect(
    page.getByRole("list", { name: /Organization.*42/ }).getByRole("checkbox", { name: "Garage" }),
  ).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(manage).toBeFocused();
  await manage.click();
  await expect(dialog.getByRole("button", { name: "Test connection" })).toBeEnabled();
  await expect(dialog.getByRole("button", { name: "Reconnect", exact: true })).toHaveCount(0);
  expect(reconnects).toEqual([]);
  expect(lookups).toEqual([scope, scope]);
  expect(unexpected).toEqual([]);
});
