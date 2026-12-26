import { expect, type Page } from "@playwright/test";
import { test } from "./owner-session";

const path = "/api/projects/storage/admin";

function action(page: Page, name: string) {
  return page.getByRole("button", { name, exact: true });
}

async function save(page: Page, name: string, status = 204) {
  const result = page.waitForResponse(
    (response) => new URL(response.url()).pathname === path && response.request().method() === "PUT",
  );
  await action(page, name).click();
  expect((await result).status()).toBe(status);
}

async function editQuota(page: Page, value: string) {
  await action(page, "Edit quota").click();
  await page.getByLabel("Limit in GiB", { exact: true }).fill(value);
}

async function saved(page: Page, quota: string | null, warning: object) {
  const response = await page.request.get(path);
  expect(response.status()).toBe(200);
  expect(await response.json()).toMatchObject({
    locations: expect.arrayContaining([
      expect.objectContaining({
        name: "Workshop Library",
        capacity: expect.objectContaining({ admin_quota_bytes: quota, warning }),
      }),
    ]),
  });
}

test("a phone edits both warning units; a stale tab cannot overwrite the saved quota", async ({ page, context }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/settings?category=storage");
  const local = "Workshop Library";
  await action(page, local).press("Enter");
  await editQuota(page, "8");
  await save(page, "Save quota");
  await saved(page, "8589934592", { kind: "off" });
  const stale = await context.newPage();
  await stale.goto("/settings?category=storage");
  await action(stale, local).click();
  await editQuota(stale, "12");

  await action(page, "Edit warning").click();
  await page.getByRole("radio", { name: "Percent" }).check();
  await page.getByLabel("Warn at or below (%)").fill("20");
  await save(page, "Save warning");
  await save(stale, "Save quota", 409);
  await expect(stale.locator('[data-code="conflict"]')).toBeVisible();
  await stale.close();
  await saved(page, "8589934592", { kind: "percent", value: 20 });

  await page.reload();
  await action(page, local).click();
  await action(page, "Edit warning").click();
  await expect(page.getByRole("radio", { name: "Percent" })).toBeChecked();
  await page.getByRole("radio", { name: "GiB" }).check();
  await page.getByLabel("Warn at or below (GiB)").fill("1");
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await save(page, "Save warning");
  await saved(page, "8589934592", { kind: "bytes", value: "1073741824" });
  await action(page, "Edit warning").click();
  await page.getByRole("radio", { name: "Off" }).check();
  await save(page, "Save warning");
  await editQuota(page, "");
  await save(page, "Save quota");
  await saved(page, null, { kind: "off" });
});
